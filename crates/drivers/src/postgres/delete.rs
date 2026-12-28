use ig_core::{DatabaseError, ErrorCode};
use tokio_postgres::{Client, Error, error::SqlState, types::Type};

use super::{
    FALLBACK_DATABASE,
    alter::quote,
    errors::{describe, while_querying},
};

const IS_TEMPLATE: &str = "SELECT datistemplate FROM pg_database WHERE datname::text = $1";
const VERSION: &str = "SELECT current_setting('server_version_num')::int4";
const FIRST_WITH_FORCE: i32 = 130_000;
const COUNT_CONNECTIONS: &str = "\
SELECT count(*)::int4 FROM pg_stat_activity
WHERE datname::text = $1 AND backend_type = 'client backend' AND pid <> pg_backend_pid()";
const CLOSE_CONNECTIONS: &str = "\
SELECT pg_terminate_backend(pid) FROM pg_stat_activity
WHERE datname::text = $1 AND pid <> pg_backend_pid()";

pub async fn check(client: &Client, name: &str) -> Result<(), DatabaseError> {
    let row = client
        .query_typed(IS_TEMPLATE, &[(&name, Type::TEXT)])
        .await;
    let rows = row.map_err(|error| while_querying(&error))?;
    let row = rows.first().ok_or(ErrorCode::DatabaseNotFound)?;
    let is_template: bool = row.try_get(0).map_err(|error| while_querying(&error))?;
    if is_template || name == FALLBACK_DATABASE {
        return Err(ErrorCode::DatabaseProtected.into());
    }
    Ok(())
}

pub async fn run(
    client: &Client,
    name: &str,
    close_connections: bool,
) -> Result<(), DatabaseError> {
    let statement = format!("DROP DATABASE {}", quote(name));
    if !close_connections {
        return drop_database(client, name, &statement).await;
    }
    let version = client.query_typed(VERSION, &[]).await;
    let version = version.and_then(|rows| rows[0].try_get::<_, i32>(0));
    if version.map_err(|error| while_querying(&error))? >= FIRST_WITH_FORCE {
        return drop_database(client, name, &format!("{statement} WITH (FORCE)")).await;
    }
    match drop_database(client, name, &statement).await {
        Err(error) if error.code == ErrorCode::DatabaseInUse => {
            client
                .query_typed(CLOSE_CONNECTIONS, &[(&name, Type::TEXT)])
                .await
                .map_err(|error| while_querying(&error))?;
            drop_database(client, name, &statement).await
        }
        result => result,
    }
}

async fn drop_database(client: &Client, name: &str, statement: &str) -> Result<(), DatabaseError> {
    match client.batch_execute(statement).await {
        Err(error) if error.code() == Some(&SqlState::OBJECT_IN_USE) => Err(DatabaseError {
            code: ErrorCode::DatabaseInUse,
            message: Some(describe(&error)),
            connections: count_connections(client, name).await.ok().flatten(),
        }),
        result => result.map_err(|error| while_querying(&error).into()),
    }
}

async fn count_connections(client: &Client, name: &str) -> Result<Option<u32>, Error> {
    let rows = client
        .query_typed(COUNT_CONNECTIONS, &[(&name, Type::TEXT)])
        .await?;
    let count: i32 = rows[0].try_get(0)?;
    Ok(u32::try_from(count).ok().filter(|count| *count > 0))
}
