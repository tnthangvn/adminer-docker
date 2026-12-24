use ig_core::{AppError, Column, ColumnKind, ColumnReference, ErrorCode, TableColumns, TableKind};
use rusqlite::{Connection, OptionalExtension};

use super::{
    SCHEMA,
    definition::{Definition, ForeignKeyDefinition},
    errors::{from_sqlite, refused},
    value::{Affinity, column_kind, quote},
};

const RELATION: &str = "\
SELECT l.type, l.wr, l.strict, m.sql
FROM pragma_table_list(?1) l
LEFT JOIN sqlite_schema m ON m.name = l.name AND m.type IN ('table', 'view')
WHERE l.schema = 'main' AND l.name = ?1";

const COLUMNS: &str = "\
SELECT name, type, \"notnull\", dflt_value, pk, hidden
FROM pragma_table_xinfo(?1)
WHERE hidden <> 1
ORDER BY cid";

const TABLE_DEFINITIONS: &str = "\
SELECT name, sql FROM sqlite_schema WHERE type = 'table' AND sql IS NOT NULL ORDER BY name";

const VIRTUAL: i64 = 2;

#[derive(Clone)]
pub struct TableColumn {
    pub column: Column,
    pub identifier: String,
    pub affinity: Affinity,
    pub default: Option<String>,
}

pub struct Relation {
    pub name: String,
    pub path: String,
    pub kind: TableKind,
    pub columns: Vec<TableColumn>,
    pub key: Vec<TableColumn>,
    pub rowid: Option<&'static str>,
    pub is_virtual: bool,
    pub sql: String,
    pub definition: Option<Definition>,
}

impl Relation {
    pub fn find(connection: &Connection, table: &str) -> Result<Self, AppError> {
        let found = connection
            .query_row(RELATION, [table], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, bool>(1)?,
                    row.get::<_, bool>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            })
            .optional()
            .map_err(from_sqlite)?;
        let (type_name, has_no_rowid, is_strict, sql) = found.ok_or(ErrorCode::TableNotFound)?;
        let is_view = type_name == "view";
        let sql = sql.unwrap_or_default();
        let mut relation = Self {
            name: table.to_owned(),
            path: quote(table),
            kind: if is_view {
                TableKind::View
            } else {
                TableKind::Table
            },
            columns: Vec::new(),
            key: Vec::new(),
            rowid: None,
            is_virtual: type_name == "virtual",
            definition: Definition::parse(&sql),
            sql,
        };
        let mut places = Vec::new();
        for (column, place) in columns(connection, table, is_strict).map_err(from_sqlite)? {
            relation.columns.push(column);
            places.push(place);
        }
        let mut keys: Vec<_> = (0..places.len())
            .filter(|&index| places[index] > 0)
            .collect();
        keys.sort_by_key(|&index| places[index]);
        let is_never_null = has_no_rowid || is_strict || relation.has_rowid_alias(&keys);
        for &index in &keys {
            relation.columns[index].column.nullable &= !is_never_null;
        }
        if relation.has_rowid_alias(&keys) && !has_no_rowid {
            relation.columns[keys[0]].column.has_default = true;
        }
        relation.key = keys
            .iter()
            .map(|&index| relation.columns[index].clone())
            .collect();
        if !is_view && !has_no_rowid {
            relation.rowid = relation.free_rowid_name();
        }
        if relation.key.is_empty() {
            relation.key.extend(relation.rowid.map(rowid_column));
        }
        relation.add_references(connection)?;
        Ok(relation)
    }

    pub fn column(&self, name: &str) -> Result<&TableColumn, AppError> {
        self.columns
            .iter()
            .find(|column| column.column.name == name)
            .ok_or_else(|| refused(format!("column \"{name}\" does not exist")))
    }

    pub fn has_alias_of_rowid(&self) -> bool {
        let keys: Vec<_> = (0..self.columns.len())
            .filter(|&index| self.columns[index].column.primary_key)
            .collect();
        self.rowid.is_some() && self.has_rowid_alias(&keys)
    }

    fn has_rowid_alias(&self, keys: &[usize]) -> bool {
        matches!(keys, [index] if {
            self.columns[*index].column.type_name.eq_ignore_ascii_case("INTEGER")
        })
    }

    fn free_rowid_name(&self) -> Option<&'static str> {
        let is_free = |name: &str| {
            let mut columns = self.columns.iter();
            columns.all(|column| !column.column.name.eq_ignore_ascii_case(name))
        };
        ["rowid", "_rowid_", "oid"]
            .into_iter()
            .find(|name| is_free(name))
    }

    fn add_references(&mut self, connection: &Connection) -> Result<(), AppError> {
        let Some(definition) = &self.definition else {
            return Ok(());
        };
        let mut keys: Vec<_> = definition.foreign_keys().map(|(_, key)| key).collect();
        keys.sort_by_key(|key| key.columns.len());
        for key in keys {
            let referenced = referenced_columns(connection, key)?;
            for (name, referenced) in key.columns.iter().zip(referenced) {
                let column = self
                    .columns
                    .iter_mut()
                    .find(|column| column.column.name.eq_ignore_ascii_case(name));
                if let Some(column) = column
                    && column.column.references.is_none()
                {
                    column.column.references = Some(ColumnReference {
                        schema: SCHEMA.to_owned(),
                        table: actual_table(connection, &key.table)?,
                        column: referenced,
                    });
                }
            }
        }
        Ok(())
    }
}

impl From<Relation> for TableColumns {
    fn from(relation: Relation) -> Self {
        Self {
            kind: relation.kind,
            row_key: relation.key.into_iter().map(|c| c.column.name).collect(),
            columns: relation.columns.into_iter().map(|c| c.column).collect(),
            comment: None,
        }
    }
}

fn columns(
    connection: &Connection,
    table: &str,
    is_strict: bool,
) -> rusqlite::Result<Vec<(TableColumn, i64)>> {
    let mut statement = connection.prepare(COLUMNS)?;
    let columns = statement.query_map([table], |row| {
        let name: String = row.get(0)?;
        let type_name: String = row.get(1)?;
        let default: Option<String> = row.get(3)?;
        let place: i64 = row.get(4)?;
        let affinity = Affinity::of(&type_name, is_strict);
        let column = TableColumn {
            identifier: quote(&name),
            affinity,
            column: Column {
                name,
                kind: column_kind(&type_name, affinity),
                type_name,
                nullable: !row.get::<_, bool>(2)?,
                primary_key: place > 0,
                has_default: default.is_some(),
                generated: row.get::<_, i64>(5)? >= VIRTUAL,
                comment: None,
                enum_values: None,
                references: None,
            },
            default,
        };
        Ok((column, place))
    })?;
    columns.collect()
}

fn rowid_column(name: &str) -> TableColumn {
    TableColumn {
        identifier: name.to_owned(),
        affinity: Affinity::Integer,
        default: None,
        column: Column {
            name: name.to_owned(),
            type_name: "INTEGER".to_owned(),
            kind: ColumnKind::Number,
            nullable: false,
            primary_key: false,
            has_default: true,
            generated: false,
            comment: None,
            enum_values: None,
            references: None,
        },
    }
}

pub fn definitions(connection: &Connection) -> Result<Vec<(String, Definition)>, AppError> {
    let mut statement = connection.prepare(TABLE_DEFINITIONS).map_err(from_sqlite)?;
    let tables = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(from_sqlite)?;
    Ok(tables
        .into_iter()
        .filter_map(|(name, sql)| Some((name, Definition::parse(&sql)?)))
        .collect())
}

pub fn actual_table(connection: &Connection, name: &str) -> Result<String, AppError> {
    let actual = connection
        .query_row(
            "SELECT name FROM sqlite_schema WHERE type = 'table' AND name = ?1 COLLATE NOCASE",
            [name],
            |row| row.get(0),
        )
        .optional()
        .map_err(from_sqlite)?;
    Ok(actual.unwrap_or_else(|| name.to_owned()))
}

pub fn referenced_columns(
    connection: &Connection,
    key: &ForeignKeyDefinition,
) -> Result<Vec<String>, AppError> {
    if !key.referenced_columns.is_empty() {
        return Ok(key.referenced_columns.clone());
    }
    let mut statement = connection
        .prepare("SELECT name FROM pragma_table_xinfo(?1) WHERE pk > 0 ORDER BY pk")
        .map_err(from_sqlite)?;
    statement
        .query_map([&key.table], |row| row.get(0))
        .and_then(Iterator::collect)
        .map_err(from_sqlite)
}
