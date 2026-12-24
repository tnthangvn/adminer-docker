use ig_core::{
    AppError, ColumnKind, ColumnReference, ErrorCode, ForeignKey, Identity, Structure,
    StructureColumn, TableCheck, TableIndex, TableKind, TablePath, TableReference, TableTrigger,
};
use mysql_async::Value;

use super::{
    SCHEMA,
    column::{TableColumn, columns},
    create::{self, Clause, CreateTable},
    pool::Connection,
    relation::schema_of,
    value::{quote, unquote},
};

const RELATED: &str = "\
SELECT 'reference' AS part, CONSTRAINT_NAME AS name, ORDINAL_POSITION AS position,
    TABLE_NAME AS a, COLUMN_NAME AS b, REFERENCED_COLUMN_NAME AS c
FROM information_schema.KEY_COLUMN_USAGE
WHERE TABLE_SCHEMA = ? AND REFERENCED_TABLE_SCHEMA = ? AND REFERENCED_TABLE_NAME = ?
UNION ALL
SELECT 'trigger', TRIGGER_NAME, ACTION_ORDER, ACTION_TIMING, EVENT_MANIPULATION, ACTION_STATEMENT
FROM information_schema.TRIGGERS
WHERE EVENT_OBJECT_SCHEMA = ? AND EVENT_OBJECT_TABLE = ?
UNION ALL
SELECT 'partition', PARTITION_NAME, PARTITION_ORDINAL_POSITION, PARTITION_METHOD,
    PARTITION_EXPRESSION, NULL
FROM information_schema.PARTITIONS
WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ? AND PARTITION_NAME IS NOT NULL";

const REFERENCES_FROM_OUTSIDE: &str = "\
SELECT TABLE_SCHEMA, TABLE_NAME, CONSTRAINT_NAME, COLUMN_NAME, REFERENCED_COLUMN_NAME
FROM information_schema.KEY_COLUMN_USAGE
WHERE REFERENCED_TABLE_SCHEMA = ? AND REFERENCED_TABLE_NAME = ? AND TABLE_SCHEMA <> ?
ORDER BY TABLE_SCHEMA, TABLE_NAME, CONSTRAINT_NAME, ORDINAL_POSITION";

pub struct Loaded {
    pub structure: Structure,
    pub parts: CreateTable,
}

pub async fn describe(
    client: &mut Connection,
    table: TablePath<'_>,
) -> Result<Structure, AppError> {
    let mut structure = load(client, table).await?.structure;
    let path = [table.database, table.table, table.database];
    let rows = client
        .query::<5>(REFERENCES_FROM_OUTSIDE, path.map(Value::from).to_vec())
        .await?;
    for row in rows {
        let [schema, table, name, column, target] = row.map(Option::unwrap_or_default);
        add_reference(&mut structure, &schema, table, name, column, target);
    }
    Ok(structure)
}

pub async fn load(client: &mut Connection, table: TablePath<'_>) -> Result<Loaded, AppError> {
    let found = columns(client, table).await?;
    let (head, columns) = found.ok_or(ErrorCode::TableNotFound)?;
    let path = format!("{}.{}", quote(table.database), quote(table.table));
    let created = client
        .query_all(&format!("SHOW CREATE TABLE {path}"), Vec::new())
        .await?;
    let created = created.into_iter().flatten().nth(1).flatten();
    let created = created.ok_or(ErrorCode::Unexpected)?;
    let (database, name) = (table.database, table.table);
    let mut related = client
        .query::<6>(
            RELATED,
            [database, database, name, database, name, database, name]
                .map(Value::from)
                .to_vec(),
        )
        .await?;
    related.sort_by_cached_key(|[_, name, position, table, ..]| {
        let position = position
            .as_deref()
            .and_then(|text| text.parse::<u32>().ok());
        (table.clone(), name.clone(), position)
    });

    let is_view = head.kind == TableKind::View;
    let parts = if is_view {
        CreateTable::default()
    } else {
        create::parse(&created).ok_or(ErrorCode::Unexpected)?
    };
    let mut structure = Structure {
        kind: head.kind,
        comment: head.comment,
        columns: columns
            .into_iter()
            .map(|column| structure_column(column, &parts, database))
            .collect(),
        indexes: parts.indexes.iter().map(table_index).collect(),
        foreign_keys: parts
            .foreign_keys
            .iter()
            .map(|key| ForeignKey {
                name: key.name.clone(),
                columns: key.columns.clone(),
                referenced_schema: referenced_schema(key, database),
                referenced_table: key.referenced_table.clone(),
                referenced_columns: key.referenced_columns.clone(),
                on_update: key.on_update.clone(),
                on_delete: key.on_delete.clone(),
            })
            .collect(),
        referenced_by: Vec::new(),
        checks: parts
            .checks
            .iter()
            .map(|(name, definition)| TableCheck {
                name: name.clone(),
                definition: definition.clone(),
            })
            .collect(),
        triggers: Vec::new(),
        partition_key: None,
        partitions: Vec::new(),
        view_definition: is_view
            .then(|| create::view_query(&created).map(str::to_owned))
            .flatten(),
        create_sql: String::new(),
    };
    structure.create_sql = if is_view {
        format!("{};\n", create::without_definer(&created))
    } else {
        format!("{created};\n")
    };
    add_related(&mut structure, name, related);
    Ok(Loaded { structure, parts })
}

fn structure_column(column: TableColumn, parts: &CreateTable, database: &str) -> StructureColumn {
    let mut described = column.column;
    let part = parts
        .columns
        .iter()
        .find(|part| part.name == described.name);
    described.primary_key = parts
        .indexes
        .iter()
        .filter(|index| index.is_primary())
        .flat_map(|index| &index.parts)
        .any(|part| part.name == described.name);
    described.references = parts
        .foreign_keys
        .iter()
        .filter_map(|key| {
            let index = key.columns.iter().position(|c| *c == described.name)?;
            Some((key, key.referenced_columns.get(index)?))
        })
        .min_by_key(|(key, _)| (key.columns.len(), &key.name))
        .map(|(key, target)| ColumnReference {
            schema: referenced_schema(key, database),
            table: key.referenced_table.clone(),
            column: target.clone(),
        });
    let has_own_collation = part.is_some_and(|part| {
        part.clauses.contains_key(&Clause::Charset) || part.clauses.contains_key(&Clause::Collation)
    });
    StructureColumn {
        default: part
            .and_then(create::Column::default)
            .map(|default| shown_default(described.kind, default)),
        collation: column.collation.filter(|_| has_own_collation),
        identity: column.is_auto_increment.then_some(Identity::ByDefault),
        column: described,
    }
}

pub fn shown_default(kind: ColumnKind, default: &str) -> String {
    match kind {
        ColumnKind::Number | ColumnKind::Boolean if default.starts_with('\'') => unquote(default),
        _ => default.to_owned(),
    }
}

fn referenced_schema(key: &create::ForeignKey, database: &str) -> String {
    let referenced = key.referenced_database.as_deref();
    schema_of(referenced.unwrap_or(database), database)
}

fn table_index(index: &create::Index) -> TableIndex {
    TableIndex {
        name: index.name.clone(),
        columns: index.parts.iter().map(|part| part.name.clone()).collect(),
        unique: index.is_unique(),
        primary: index.is_primary(),
        method: index.method(),
        definition: index.definition.clone(),
    }
}

fn add_reference(
    structure: &mut Structure,
    schema: &str,
    table: String,
    name: String,
    column: String,
    target: String,
) {
    let is_same = |last: &&mut TableReference| {
        last.schema == schema && last.table == table && last.name == name
    };
    match structure.referenced_by.last_mut().filter(is_same) {
        Some(last) => {
            last.columns.push(column);
            last.referenced_columns.push(target);
        }
        None => structure.referenced_by.push(TableReference {
            schema: schema.to_owned(),
            table,
            name,
            columns: vec![column],
            referenced_columns: vec![target],
        }),
    }
}

fn add_related(structure: &mut Structure, table: &str, related: Vec<[Option<String>; 6]>) {
    let mut partitions = Vec::new();
    for [part, name, position, a, b, c] in related {
        let name = name.unwrap_or_default();
        let (a, b) = (a.unwrap_or_default(), b.unwrap_or_default());
        match part.as_deref() {
            Some("reference") => {
                add_reference(structure, SCHEMA, a, name, b, c.unwrap_or_default());
            }
            Some("trigger") => {
                let definition = format!(
                    "CREATE TRIGGER {} {a} {b} ON {} FOR EACH ROW {}",
                    quote(&name),
                    quote(table),
                    c.unwrap_or_default().trim_end_matches([';', ' ', '\n'])
                );
                structure.triggers.push(TableTrigger { name, definition });
            }
            _ => {
                structure.partition_key = Some(match b.as_str() {
                    "" => a,
                    expression => format!("{a} ({expression})"),
                });
                let position = position.and_then(|text| text.parse::<u32>().ok());
                partitions.push((position, name));
            }
        }
    }
    partitions.sort();
    partitions.dedup();
    structure.partitions = partitions.into_iter().map(|(_, name)| name).collect();
    if !structure.triggers.is_empty() {
        structure.create_sql.push_str("\nDELIMITER ;;\n");
        for trigger in &structure.triggers {
            structure.create_sql.push_str(&trigger.definition);
            structure.create_sql.push_str("\n;;\n");
        }
        structure.create_sql.push_str("DELIMITER ;\n");
    }
}
