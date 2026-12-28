use ig_core::{AppError, GraphColumn, GraphForeignKey, GraphTable, GraphTableKind, SchemaGraph};
use tokio_postgres::{Client, types::Type};

use super::{browse::collect, errors::while_querying};

const TABLES: &str = "\
SELECT c.relname, c.relkind = 'p' AS is_partitioned, a.attname,
    format_type(a.atttypid, a.atttypmod) AS type_name,
    NOT (a.attnotnull OR t.typnotnull) AS nullable,
    COALESCE(a.attnum = ANY (p.conkey), false) AS primary_key
FROM pg_class c
JOIN pg_namespace n ON n.oid = c.relnamespace
LEFT JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped
LEFT JOIN pg_type t ON t.oid = a.atttypid
LEFT JOIN pg_constraint p ON p.conrelid = c.oid AND p.contype = 'p'
WHERE n.nspname = $1 AND c.relkind IN ('r', 'p') AND NOT c.relispartition
ORDER BY c.relname, a.attnum";

const FOREIGN_KEYS: &str = "\
WITH action (code, name) AS (
    VALUES ('a', 'NO ACTION'), ('r', 'RESTRICT'), ('c', 'CASCADE'), ('n', 'SET NULL'), ('d', 'SET DEFAULT')
)
SELECT k.conname, c.relname,
    ARRAY(
        SELECT a.attname::text
        FROM unnest(k.conkey) WITH ORDINALITY u (attnum, position)
        JOIN pg_attribute a ON a.attrelid = k.conrelid AND a.attnum = u.attnum
        ORDER BY u.position
    ) AS columns,
    rn.nspname AS referenced_schema, r.relname AS referenced_table,
    ARRAY(
        SELECT a.attname::text
        FROM unnest(k.confkey) WITH ORDINALITY u (attnum, position)
        JOIN pg_attribute a ON a.attrelid = k.confrelid AND a.attnum = u.attnum
        ORDER BY u.position
    ) AS referenced_columns,
    (SELECT x.name FROM action x WHERE x.code = k.confupdtype::text) AS on_update,
    (SELECT x.name FROM action x WHERE x.code = k.confdeltype::text) AS on_delete,
    EXISTS (
        SELECT FROM pg_index i
        WHERE i.indrelid = k.conrelid AND i.indisunique AND i.indisvalid AND i.indpred IS NULL
            AND (i.indkey::int2[])[0:i.indnkeyatts - 1] <@ k.conkey
    ) AS is_unique
FROM pg_constraint k
JOIN pg_class c ON c.oid = k.conrelid
JOIN pg_namespace n ON n.oid = c.relnamespace
JOIN pg_class r ON r.oid = k.confrelid
JOIN pg_namespace rn ON rn.oid = r.relnamespace
WHERE k.contype = 'f' AND k.conparentid = 0 AND n.nspname = $1 AND NOT c.relispartition
ORDER BY c.relname, k.conname";

pub async fn read(client: &Client, schema: &str) -> Result<SchemaGraph, AppError> {
    let rows = client
        .query_typed(TABLES, &[(&schema, Type::TEXT)])
        .await
        .map_err(|error| while_querying(&error))?;
    let columns = collect(&rows, |row| {
        let name: Option<String> = row.try_get("attname")?;
        let column = match name {
            Some(name) => Some(GraphColumn {
                name,
                type_name: row.try_get("type_name")?,
                nullable: row.try_get("nullable")?,
                primary_key: row.try_get("primary_key")?,
            }),
            None => None,
        };
        let table: String = row.try_get("relname")?;
        let is_partitioned: bool = row.try_get("is_partitioned")?;
        Ok((table, is_partitioned, column))
    })?;
    let mut tables: Vec<GraphTable> = Vec::new();
    for (name, is_partitioned, column) in columns {
        if tables.last().is_none_or(|table| table.name != name) {
            tables.push(GraphTable {
                name,
                kind: if is_partitioned {
                    GraphTableKind::PartitionedTable
                } else {
                    GraphTableKind::Table
                },
                columns: Vec::new(),
            });
        }
        if let Some(table) = tables.last_mut() {
            table.columns.extend(column);
        }
    }

    let rows = client
        .query_typed(FOREIGN_KEYS, &[(&schema, Type::TEXT)])
        .await
        .map_err(|error| while_querying(&error))?;
    let foreign_keys = collect(&rows, |row| {
        Ok(GraphForeignKey {
            name: row.try_get("conname")?,
            table: row.try_get("relname")?,
            columns: row.try_get("columns")?,
            referenced_schema: row.try_get("referenced_schema")?,
            referenced_table: row.try_get("referenced_table")?,
            referenced_columns: row.try_get("referenced_columns")?,
            on_update: row.try_get("on_update")?,
            on_delete: row.try_get("on_delete")?,
            unique: row.try_get("is_unique")?,
        })
    })?;
    Ok(SchemaGraph {
        tables,
        foreign_keys,
    })
}
