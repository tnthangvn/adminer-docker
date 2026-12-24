use std::collections::HashMap;

use ig_core::{AppError, ColumnReference, ErrorCode, TableColumns, TableKind, TablePath};
use mysql_async::Value;

use super::{
    SCHEMA,
    column::{TableColumn, columns},
    errors::refused,
    pool::Connection,
    value::quote,
};

const KEYS: &str = "\
SELECT 'unique' AS part, INDEX_NAME AS name, SEQ_IN_INDEX AS position, COLUMN_NAME AS column_name,
    NULLABLE AS a, NULL AS b, NULL AS c
FROM information_schema.STATISTICS
WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ? AND NON_UNIQUE = 0
UNION ALL
SELECT 'reference', CONSTRAINT_NAME, ORDINAL_POSITION, COLUMN_NAME,
    REFERENCED_TABLE_SCHEMA, REFERENCED_TABLE_NAME, REFERENCED_COLUMN_NAME
FROM information_schema.KEY_COLUMN_USAGE
WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ? AND REFERENCED_TABLE_NAME IS NOT NULL";

pub struct Relation {
    pub path: String,
    pub columns: Vec<TableColumn>,
    kind: TableKind,
    comment: Option<String>,
    row_key: Vec<String>,
}

pub struct KeyPart {
    pub name: String,
    pub position: u32,
    pub column: Option<String>,
    pub nullable: bool,
}

impl Relation {
    pub async fn find(client: &mut Connection, table: TablePath<'_>) -> Result<Self, AppError> {
        let found = columns(client, table).await?;
        let (head, mut columns) = found.ok_or(ErrorCode::TableNotFound)?;
        let path = [table.database, table.table, table.database, table.table];
        let rows = client
            .query::<7>(KEYS, path.map(Value::from).to_vec())
            .await?;

        let mut unique = Vec::new();
        let mut references = Vec::new();
        for [part, name, position, column, a, b, c] in rows {
            let name = name.unwrap_or_default();
            if part.as_deref() == Some("unique") {
                unique.push(KeyPart {
                    name,
                    position: position.and_then(|text| text.parse().ok()).unwrap_or(0),
                    column,
                    nullable: a.as_deref() == Some("YES"),
                });
            } else if let (Some(column), Some(database), Some(table), Some(target)) =
                (column, a, b, c)
            {
                references.push((name, column, database, table, target));
            }
        }
        let mut widths: HashMap<String, usize> = HashMap::new();
        for (name, ..) in &references {
            *widths.entry(name.clone()).or_default() += 1;
        }
        references.sort_by_cached_key(|(name, ..)| (widths[name], name.clone()));
        for column in &mut columns {
            let name = &column.column.name;
            column.column.primary_key = unique
                .iter()
                .any(|part| part.name == "PRIMARY" && part.column.as_ref() == Some(name));
            let reference = references.iter().find(|(_, column, ..)| column == name);
            column.column.references =
                reference.map(|(_, _, database, referenced, target)| ColumnReference {
                    schema: schema_of(database, table.database),
                    table: referenced.clone(),
                    column: target.clone(),
                });
        }
        Ok(Self {
            path: format!("{}.{}", quote(table.database), quote(table.table)),
            columns,
            kind: head.kind,
            comment: head.comment,
            row_key: row_key(unique),
        })
    }

    pub fn column(&self, name: &str) -> Result<&TableColumn, AppError> {
        self.columns
            .iter()
            .find(|column| column.column.name == name)
            .ok_or_else(|| refused(format!("Unknown column '{name}'")))
    }

    pub fn key_columns(&self) -> Result<Vec<&TableColumn>, AppError> {
        self.row_key.iter().map(|name| self.column(name)).collect()
    }
}

pub fn schema_of(database: &str, current: &str) -> String {
    if database == current {
        SCHEMA
    } else {
        database
    }
    .to_owned()
}

pub fn row_key(mut parts: Vec<KeyPart>) -> Vec<String> {
    parts.sort_by(|a, b| (&a.name, a.position).cmp(&(&b.name, b.position)));
    parts
        .chunk_by(|a, b| a.name == b.name)
        .filter(|key| {
            key.iter()
                .all(|part| part.column.is_some() && !part.nullable)
        })
        .min_by_key(|key| (key[0].name != "PRIMARY", key.len()))
        .into_iter()
        .flatten()
        .filter_map(|part| part.column.clone())
        .collect()
}

impl From<Relation> for TableColumns {
    fn from(relation: Relation) -> Self {
        Self {
            kind: relation.kind,
            columns: relation.columns.into_iter().map(|c| c.column).collect(),
            row_key: relation.row_key,
            comment: relation.comment,
        }
    }
}
