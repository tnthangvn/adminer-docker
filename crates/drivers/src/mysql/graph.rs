use std::collections::HashMap;

use ig_core::{AppError, GraphColumn, GraphForeignKey, GraphTable, GraphTableKind, SchemaGraph};
use mysql_async::Value;

use super::{pool::Connection, relation::schema_of};

const TABLES: &str = "\
SELECT TABLE_NAME, CREATE_OPTIONS FROM information_schema.TABLES
WHERE TABLE_SCHEMA = ? AND TABLE_TYPE IN ('BASE TABLE', 'SYSTEM VERSIONED')
ORDER BY TABLE_NAME";

const COLUMNS: &str = "\
SELECT TABLE_NAME, COLUMN_NAME, COLUMN_TYPE, IS_NULLABLE FROM information_schema.COLUMNS
WHERE TABLE_SCHEMA = ? ORDER BY TABLE_NAME, ORDINAL_POSITION";

const KEYS: &str = "\
SELECT 'unique' AS part, TABLE_NAME AS table_name, INDEX_NAME AS name, SEQ_IN_INDEX AS position,
    COLUMN_NAME AS column_name, NULL AS a, NULL AS b, NULL AS c
FROM information_schema.STATISTICS
WHERE TABLE_SCHEMA = ? AND NON_UNIQUE = 0
UNION ALL
SELECT 'reference', TABLE_NAME, CONSTRAINT_NAME, ORDINAL_POSITION, COLUMN_NAME,
    REFERENCED_TABLE_SCHEMA, REFERENCED_TABLE_NAME, REFERENCED_COLUMN_NAME
FROM information_schema.KEY_COLUMN_USAGE
WHERE TABLE_SCHEMA = ? AND REFERENCED_TABLE_NAME IS NOT NULL
UNION ALL
SELECT 'rule', TABLE_NAME, CONSTRAINT_NAME, 0, NULL, UPDATE_RULE, DELETE_RULE, NULL
FROM information_schema.REFERENTIAL_CONSTRAINTS
WHERE CONSTRAINT_SCHEMA = ?
ORDER BY part, table_name, name, position";

pub async fn read(client: &mut Connection, database: &str) -> Result<SchemaGraph, AppError> {
    let keys = client
        .query::<8>(KEYS, vec![Value::from(database); 3])
        .await?;
    let mut unique: HashMap<(String, String), Vec<Option<String>>> = HashMap::new();
    let mut rules: HashMap<(String, String), (Option<String>, Option<String>)> = HashMap::new();
    let mut foreign_keys: Vec<GraphForeignKey> = Vec::new();
    for [part, table, name, _, column, a, b, c] in keys {
        let (table, name) = (table.unwrap_or_default(), name.unwrap_or_default());
        match part.as_deref() {
            Some("unique") => {
                unique.entry((table, name)).or_default().push(column);
                continue;
            }
            Some("rule") => {
                rules.insert((table, name), (a, b));
                continue;
            }
            _ => {}
        }
        if foreign_keys
            .last()
            .is_none_or(|key| key.table != table || key.name != name)
        {
            foreign_keys.push(GraphForeignKey {
                name,
                table,
                columns: Vec::new(),
                referenced_schema: schema_of(&a.unwrap_or_default(), database),
                referenced_table: b.unwrap_or_default(),
                referenced_columns: Vec::new(),
                on_update: String::new(),
                on_delete: String::new(),
                unique: false,
            });
        }
        if let Some(key) = foreign_keys.last_mut() {
            key.columns.extend(column);
            key.referenced_columns.extend(c);
        }
    }
    let mut unique_by_table: HashMap<&str, Vec<&Vec<Option<String>>>> = HashMap::new();
    for ((table, _), columns) in &unique {
        unique_by_table.entry(table).or_default().push(columns);
    }
    for key in &mut foreign_keys {
        let covers = |columns: &&Vec<Option<String>>| {
            let mut columns = columns.iter();
            columns.all(|column| {
                column
                    .as_ref()
                    .is_some_and(|name| key.columns.contains(name))
            })
        };
        let candidates = unique_by_table.get(key.table.as_str());
        let (on_update, on_delete) = rules
            .remove(&(key.table.clone(), key.name.clone()))
            .unwrap_or_default();
        key.on_update = on_update.unwrap_or_else(|| "NO ACTION".to_owned());
        key.on_delete = on_delete.unwrap_or_else(|| "NO ACTION".to_owned());
        key.unique = candidates.is_some_and(|all| all.iter().any(covers));
    }

    let rows = client
        .query::<4>(COLUMNS, vec![Value::from(database)])
        .await?;
    let mut columns: HashMap<String, Vec<GraphColumn>> = HashMap::new();
    for [table, name, type_name, nullable] in rows {
        let of_table = columns.entry(table.unwrap_or_default()).or_default();
        of_table.push(GraphColumn {
            primary_key: false,
            name: name.unwrap_or_default(),
            type_name: type_name.unwrap_or_default(),
            nullable: nullable.as_deref() == Some("YES"),
        });
    }
    let rows = client
        .query::<2>(TABLES, vec![Value::from(database)])
        .await?;
    let tables = rows.into_iter().filter_map(|[name, options]| {
        let name = name?;
        let mut columns = columns.remove(&name)?;
        if let Some(primary) = unique.get(&(name.clone(), "PRIMARY".to_owned())) {
            for column in &mut columns {
                column.primary_key = primary.iter().flatten().any(|key| *key == column.name);
            }
        }
        let is_partitioned = options.is_some_and(|options| options.contains("partitioned"));
        Some(GraphTable {
            name,
            kind: if is_partitioned {
                GraphTableKind::PartitionedTable
            } else {
                GraphTableKind::Table
            },
            columns,
        })
    });
    Ok(SchemaGraph {
        tables: tables.collect(),
        foreign_keys,
    })
}
