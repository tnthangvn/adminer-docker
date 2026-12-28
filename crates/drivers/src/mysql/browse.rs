use std::collections::HashMap;

use ig_core::{AppError, Database, DatabaseSize, Schema, Table};
use mysql_async::Value;

use super::{
    SCHEMA,
    column::{table_comment, table_kind},
    pool::Connection,
};

const DATABASES: &str = "\
SELECT SCHEMA_NAME
FROM information_schema.SCHEMATA
WHERE SCHEMA_NAME NOT IN ('information_schema', 'mysql', 'performance_schema', 'sys')
ORDER BY SCHEMA_NAME";

const SIZES: &str = "\
SELECT max(TABLE_SCHEMA), sum(coalesce(DATA_LENGTH, 0) + coalesce(INDEX_LENGTH, 0))
FROM information_schema.TABLES
WHERE TABLE_SCHEMA NOT IN ('information_schema', 'mysql', 'performance_schema', 'sys')
GROUP BY CAST(TABLE_SCHEMA AS BINARY)";

const TABLES: &str = "\
SELECT TABLE_NAME, TABLE_TYPE, CREATE_OPTIONS, TABLE_COMMENT, TABLE_ROWS, DATA_LENGTH, INDEX_LENGTH
FROM information_schema.TABLES
WHERE TABLE_SCHEMA = ? AND TABLE_TYPE <> 'SEQUENCE'
ORDER BY TABLE_NAME";

const SCHEMAS: &str = "\
SELECT count(t.TABLE_NAME)
FROM information_schema.SCHEMATA s
LEFT JOIN information_schema.TABLES t
    ON t.TABLE_SCHEMA = s.SCHEMA_NAME AND t.TABLE_TYPE <> 'SEQUENCE'
WHERE s.SCHEMA_NAME = ?
GROUP BY s.SCHEMA_NAME";

pub async fn databases(client: &mut Connection) -> Result<Vec<Database>, AppError> {
    let rows = client.query::<1>(DATABASES, Vec::new()).await?;
    let names = rows.into_iter().flatten().flatten();
    Ok(names
        .map(|name| Database {
            name,
            is_protected: false,
        })
        .collect())
}

pub async fn database_sizes(client: &mut Connection) -> Result<Vec<DatabaseSize>, AppError> {
    let rows = client.query::<2>(SIZES, Vec::new()).await?;
    let sizes: HashMap<_, _> = rows
        .into_iter()
        .filter_map(|[name, size]| Some((name?, number(size))))
        .collect();
    let databases = databases(client).await?.into_iter();
    let sizes = databases.map(|Database { name, .. }| DatabaseSize {
        size_bytes: sizes.get(&name).copied().unwrap_or(Some(0)),
        name,
    });
    Ok(sizes.collect())
}

pub async fn schemas(client: &mut Connection, database: &str) -> Result<Vec<Schema>, AppError> {
    let rows = client.query::<1>(SCHEMAS, vec![database.into()]).await?;
    let schemas = rows.into_iter().map(|[count]| Schema {
        name: SCHEMA.to_owned(),
        table_count: number(count).unwrap_or(0),
        is_default: true,
    });
    Ok(schemas.collect())
}

pub async fn tables(client: &mut Connection, database: &str) -> Result<Vec<Table>, AppError> {
    let rows = client
        .query::<7>(TABLES, vec![Value::from(database)])
        .await?;
    let tables = rows.into_iter().map(|row| {
        let [name, kind, options, comment, rows, data, index] = row;
        let kind = table_kind(kind.as_deref(), options.as_deref());
        let (data_bytes, index_bytes) = (number(data), number(index));
        Table {
            name: name.unwrap_or_default(),
            kind,
            comment: table_comment(kind, comment),
            row_estimate: number(rows),
            data_bytes,
            index_bytes,
            total_bytes: data_bytes
                .zip(index_bytes)
                .map(|(data, index)| data + index),
        }
    });
    Ok(tables.collect())
}

fn number(text: Option<String>) -> Option<i64> {
    text?.parse().ok()
}
