use std::time::Duration;

use ig_core::{AppError, DatabaseError, ErrorCode};
use mysql_async::Error;
use tokio::time::sleep;

use super::{errors::while_querying, pool::Connection, value::quote};

const PROTECTED: [&str; 4] = ["information_schema", "mysql", "performance_schema", "sys"];
pub const EXISTS: &str = "\
SELECT SCHEMA_NAME FROM information_schema.SCHEMATA
WHERE SCHEMA_NAME = ?
    AND (@@lower_case_table_names <> 0 OR CAST(SCHEMA_NAME AS BINARY) = CAST(? AS BINARY))";
const CONNECTIONS: &str = "\
SELECT ID FROM information_schema.PROCESSLIST
WHERE DB = ? AND ID <> CONNECTION_ID()
    AND (@@lower_case_table_names <> 0 OR CAST(DB AS BINARY) = CAST(? AS BINARY))";
const LOCK_WAIT_TIMEOUT: u16 = 1205;
const NO_SUCH_THREAD: u16 = 1094;
const CLOSING_CHECKS: usize = 10;
const CLOSING_INTERVAL: Duration = Duration::from_millis(100);

pub async fn check(client: &mut Connection, name: &str) -> Result<(), DatabaseError> {
    if is_protected(name) {
        return Err(ErrorCode::DatabaseProtected.into());
    }
    let found = client.query::<1>(EXISTS, vec![name.into(), name.into()]);
    if found.await?.is_empty() {
        return Err(ErrorCode::DatabaseNotFound.into());
    }
    Ok(())
}

pub async fn run(
    client: &mut Connection,
    name: &str,
    close_connections: bool,
) -> Result<(), DatabaseError> {
    let mut others = connections(client, name).await?;
    for _ in 0..CLOSING_CHECKS {
        if others.is_empty() {
            break;
        }
        sleep(CLOSING_INTERVAL).await;
        others = connections(client, name).await?;
    }
    if !others.is_empty() && !close_connections {
        return Err(DatabaseError {
            code: ErrorCode::DatabaseInUse,
            message: None,
            connections: u32::try_from(others.len()).ok(),
        });
    }
    let statement = format!("DROP DATABASE {}", quote(name));
    match client.try_run(&statement).await {
        Err(Error::Server(error)) if error.code == LOCK_WAIT_TIMEOUT && !others.is_empty() => {
            close(client, &others).await?;
            client.run(&statement).await?;
        }
        Err(error) => return Err(while_querying(&error).into()),
        Ok(()) => {
            let _ = close(client, &others).await;
        }
    }
    Ok(())
}

async fn connections(client: &mut Connection, name: &str) -> Result<Vec<u64>, AppError> {
    let rows = client.query::<1>(CONNECTIONS, vec![name.into(), name.into()]);
    let ids = rows.await?.into_iter().flatten().flatten();
    Ok(ids.filter_map(|id| id.parse().ok()).collect())
}

async fn close(client: &mut Connection, connections: &[u64]) -> Result<(), AppError> {
    for id in connections {
        match client.try_run(&format!("KILL {id}")).await {
            Err(Error::Server(error)) if error.code == NO_SUCH_THREAD => {}
            result => result.map_err(|error| while_querying(&error))?,
        }
    }
    Ok(())
}

fn is_protected(name: &str) -> bool {
    PROTECTED
        .iter()
        .any(|protected| protected.eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protects_the_databases_of_the_server() {
        for (name, expected) in [
            ("mysql", true),
            ("SYS", true),
            ("Information_Schema", true),
            ("performance_schema", true),
            ("mysql_backup", false),
            ("", false),
        ] {
            assert_eq!(is_protected(name), expected, "{name}");
        }
    }
}
