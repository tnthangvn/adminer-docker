use futures_util::{StreamExt, TryStreamExt, stream};
use ig_core::{AppError, Database, DatabaseSize, ErrorCode, Schema, Table, TableKind};
use tokio_postgres::{Client, Error, Row, types::Type};

use super::errors::while_querying;

const DATABASES: &str = "\
SELECT datname, oid, datistemplate OR datname = 'postgres'
FROM pg_database
WHERE datallowconn AND NOT datistemplate AND has_database_privilege(oid, 'CONNECT')
ORDER BY datname";

const DATABASE_SIZE: &str = "SELECT pg_database_size($1::oid)";
const SIZES_AT_ONCE: usize = 8;

const SCHEMAS: &str = "\
SELECT n.nspname, count(c.oid)
FROM pg_namespace n
LEFT JOIN pg_class c
    ON c.relnamespace = n.oid
    AND c.relkind IN ('r', 'p', 'v', 'm', 'f')
    AND NOT c.relispartition
WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
GROUP BY n.nspname
ORDER BY n.nspname";

const TABLES: &str = "\
WITH RECURSIVE listed AS (
    SELECT c.oid, c.relname, c.relkind
    FROM pg_class c
    JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE n.nspname = $1
        AND c.relkind IN ('r', 'p', 'v', 'm', 'f')
        AND NOT c.relispartition
), member AS (
    SELECT oid AS root, oid, relkind FROM listed
    UNION ALL
    SELECT m.root, c.oid, c.relkind
    FROM member m
    JOIN pg_inherits i ON i.inhparent = m.oid
    JOIN pg_class c ON c.oid = i.inhrelid
    WHERE m.relkind = 'p'
), size AS (
    SELECT m.root,
        sum(c.reltuples::float8) FILTER (WHERE c.reltuples >= 0)::int8 AS row_estimate,
        sum(pg_table_size(c.oid))::int8 AS data_bytes,
        sum(pg_indexes_size(c.oid))::int8 AS index_bytes
    FROM member m
    JOIN pg_class c ON c.oid = m.oid
    WHERE c.relkind IN ('r', 'm', 'f')
    GROUP BY m.root
)
SELECT l.relname, l.relkind, obj_description(l.oid, 'pg_class') AS comment,
    s.row_estimate,
    CASE WHEN l.relkind <> 'f' THEN s.data_bytes END AS data_bytes,
    CASE WHEN l.relkind <> 'f' THEN s.index_bytes END AS index_bytes,
    CASE WHEN l.relkind <> 'f' THEN s.data_bytes + s.index_bytes END AS total_bytes
FROM listed l
LEFT JOIN size s ON s.root = l.oid
ORDER BY l.relname";

pub async fn databases(client: &Client) -> Result<Vec<Database>, AppError> {
    let rows = client
        .query_typed(DATABASES, &[])
        .await
        .map_err(|error| while_querying(&error))?;
    collect(&rows, |row| {
        Ok(Database {
            name: row.try_get(0)?,
            is_protected: row.try_get(2)?,
        })
    })
}

pub async fn database_sizes(client: &Client) -> Result<Vec<DatabaseSize>, AppError> {
    let rows = client
        .query_typed(DATABASES, &[])
        .await
        .map_err(|error| while_querying(&error))?;
    let databases = collect(&rows, |row| Ok((row.try_get(0)?, row.try_get(1)?)))?;
    stream::iter(databases)
        .map(async |(name, oid): (String, u32)| {
            let size_bytes = database_size(client, oid).await?;
            Ok(DatabaseSize { name, size_bytes })
        })
        .buffered(SIZES_AT_ONCE)
        .try_collect()
        .await
}

async fn database_size(client: &Client, oid: u32) -> Result<Option<i64>, AppError> {
    let answer = client
        .query_typed(DATABASE_SIZE, &[(&oid, Type::OID)])
        .await
        .and_then(|rows| rows.first().map_or(Ok(None), |row| row.try_get(0)));
    answer.or_else(|error| match while_querying(&error) {
        lost if lost.code == ErrorCode::ConnectionLost => Err(lost),
        _ => Ok(None),
    })
}

pub async fn schemas(client: &Client) -> Result<Vec<Schema>, AppError> {
    let rows = client
        .query_typed(SCHEMAS, &[])
        .await
        .map_err(|error| while_querying(&error))?;
    let mut schemas = collect(&rows, |row| {
        Ok(Schema {
            name: row.try_get(0)?,
            table_count: row.try_get(1)?,
            is_default: false,
        })
    })?;
    let default = schemas
        .iter()
        .position(|schema| schema.name == "public")
        .or_else(|| schemas.iter().position(|schema| schema.table_count > 0));
    if let Some(index) = default {
        schemas[index].is_default = true;
    }
    Ok(schemas)
}

pub async fn tables(client: &Client, schema: &str) -> Result<Vec<Table>, AppError> {
    let rows = client
        .query_typed(TABLES, &[(&schema, Type::TEXT)])
        .await
        .map_err(|error| while_querying(&error))?;
    collect(&rows, |row| {
        Ok(Table {
            name: row.try_get("relname")?,
            kind: table_kind(row.try_get("relkind")?),
            comment: row.try_get("comment")?,
            row_estimate: row.try_get("row_estimate")?,
            data_bytes: row.try_get("data_bytes")?,
            index_bytes: row.try_get("index_bytes")?,
            total_bytes: row.try_get("total_bytes")?,
        })
    })
}

pub fn collect<T>(
    rows: &[Row],
    read: impl Fn(&Row) -> Result<T, Error>,
) -> Result<Vec<T>, AppError> {
    rows.iter()
        .map(read)
        .collect::<Result<_, _>>()
        .map_err(|error| while_querying(&error))
}

pub fn table_kind(relkind: i8) -> TableKind {
    match relkind as u8 {
        b'p' => TableKind::PartitionedTable,
        b'v' => TableKind::View,
        b'm' => TableKind::MaterializedView,
        b'f' => TableKind::ForeignTable,
        _ => TableKind::Table,
    }
}
