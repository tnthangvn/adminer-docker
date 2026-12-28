use std::collections::{HashMap, HashSet};

use ig_core::{AppError, GraphColumn, GraphForeignKey, GraphTable, GraphTableKind, SchemaGraph};
use rusqlite::Connection;

use super::{
    SCHEMA,
    browse::list,
    definition::ConstraintKind,
    relation::{definitions, referenced_columns},
};

const COLUMNS: &str = "\
SELECT l.name, c.name, c.type, c.\"notnull\" OR c.pk > 0 AND (
        l.wr OR l.strict OR upper(c.type) = 'INTEGER' AND 1 = (
            SELECT count(*) FROM pragma_table_xinfo(l.name) WHERE pk > 0
        )
    ), c.pk > 0
FROM pragma_table_list l, pragma_table_xinfo(l.name) c
WHERE l.schema = 'main' AND l.type = 'table' AND l.name NOT LIKE 'sqlite\\_%' ESCAPE '\\'
ORDER BY l.name, c.cid";

const UNIQUE_INDEXES: &str = "\
SELECT l.name, i.name, c.name
FROM pragma_table_list l, pragma_index_list(l.name) i, pragma_index_info(i.name) c
WHERE l.schema = 'main' AND l.type = 'table' AND i.\"unique\" AND NOT i.partial";

pub fn read(connection: &Connection) -> Result<SchemaGraph, AppError> {
    let columns = list(connection, COLUMNS, |row| {
        let column = GraphColumn {
            name: row.get(1)?,
            type_name: row.get(2)?,
            nullable: !row.get::<_, bool>(3)?,
            primary_key: row.get(4)?,
        };
        Ok((row.get::<_, String>(0)?, column))
    })?;
    let mut tables: Vec<GraphTable> = Vec::new();
    for (name, column) in columns {
        if tables.last().is_none_or(|table| table.name != name) {
            tables.push(GraphTable {
                name,
                kind: GraphTableKind::Table,
                columns: Vec::new(),
            });
        }
        if let Some(table) = tables.last_mut() {
            table.columns.push(column);
        }
    }

    let parts = list(connection, UNIQUE_INDEXES, |row| {
        let index: (String, String) = (row.get(0)?, row.get(1)?);
        Ok((index, row.get::<_, Option<String>>(2)?))
    })?;
    let mut indexes: HashMap<_, Vec<Option<String>>> = HashMap::new();
    for (index, column) in parts {
        indexes.entry(index).or_default().push(column);
    }
    let names: HashMap<_, _> = tables
        .iter()
        .map(|table| (table.name.to_lowercase(), table.name.clone()))
        .collect();
    let mut foreign_keys = Vec::new();
    for (table, definition) in definitions(connection)? {
        for (name, constraint) in definition.named_constraints(&table) {
            let ConstraintKind::ForeignKey(key) = &constraint.kind else {
                continue;
            };
            let own: HashSet<_> = key.columns.iter().map(|name| name.to_lowercase()).collect();
            let is_unique_by = |columns: &[Option<String>]| {
                let mut columns = columns.iter();
                columns.all(|column| {
                    let column = column.as_ref().map(|name| name.to_lowercase());
                    column.is_some_and(|name| own.contains(&name))
                })
            };
            let primary = definition.primary_key().map(|key| {
                let columns = key.columns.iter().cloned().map(Some);
                columns.collect::<Vec<_>>()
            });
            let unique = primary.is_some_and(|columns| is_unique_by(&columns))
                || indexes
                    .iter()
                    .any(|((owner, _), columns)| *owner == table && is_unique_by(columns));
            let referenced_table = names.get(&key.table.to_lowercase()).unwrap_or(&key.table);
            foreign_keys.push(GraphForeignKey {
                name,
                table: table.clone(),
                columns: key.columns.clone(),
                referenced_schema: SCHEMA.to_owned(),
                referenced_table: referenced_table.clone(),
                referenced_columns: referenced_columns(connection, key)?,
                on_update: key.on_update.clone(),
                on_delete: key.on_delete.clone(),
                unique,
            });
        }
    }
    foreign_keys.sort_by(|a, b| (&a.table, &a.name).cmp(&(&b.table, &b.name)));
    Ok(SchemaGraph {
        tables,
        foreign_keys,
    })
}
