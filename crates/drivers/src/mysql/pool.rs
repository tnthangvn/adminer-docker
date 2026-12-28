use std::{
    collections::HashMap,
    mem,
    ops::{Deref, DerefMut},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use futures_util::future::join_all;
use ig_core::{AppError, ErrorCode};
use mysql_async::{Conn, Error, Row, Value, prelude::Queryable};
use tokio::{
    runtime::Handle,
    sync::{OwnedSemaphorePermit, Semaphore},
    time::timeout,
};

use super::{
    errors::{not_undone, while_querying},
    link::{CONNECT_TIMEOUT, Link},
    value::{literal, text},
};

const MAX_CLIENTS: usize = 5;
const CLOSE_TIMEOUT: Duration = Duration::from_secs(3);
const SETTINGS: &str = "SELECT @@SESSION.sql_mode, VERSION(), @@max_allowed_packet";
const KEPT_MODES: [&str; 11] = [
    "ALLOW_INVALID_DATES",
    "ERROR_FOR_DIVISION_BY_ZERO",
    "NO_AUTO_VALUE_ON_ZERO",
    "NO_ENGINE_SUBSTITUTION",
    "NO_UNSIGNED_SUBTRACTION",
    "NO_ZERO_DATE",
    "NO_ZERO_IN_DATE",
    "ONLY_FULL_GROUP_BY",
    "STRICT_ALL_TABLES",
    "STRICT_TRANS_TABLES",
    "TIME_TRUNCATE_FRACTIONAL",
];
const KEPT_CHANGES: u16 = 1196;
const BEGIN: &str = "START TRANSACTION";
const BEGIN_UNWRAPPED: &str = "DO 1";

pub type Fields<const N: usize> = [Option<String>; N];

pub struct Connection {
    pub conn: Conn,
    pub is_mariadb: bool,
    pub max_statement: usize,
}

pub struct Pool {
    link: Link,
    permits: Arc<Semaphore>,
    idle: Mutex<Vec<Connection>>,
}

pub struct Lease {
    pool: Arc<Pool>,
    connection: Option<Connection>,
    permit: Option<OwnedSemaphorePermit>,
}

impl Connection {
    pub async fn open(link: &Link) -> Result<Self, AppError> {
        let conn = link.connect().await?;
        let mut connection = Self {
            conn,
            is_mariadb: false,
            max_statement: 0,
        };
        let modes = session_modes(&connection.read_settings().await?);
        let mut statement = format!(
            "SET NAMES utf8mb4, autocommit = 1, sql_mode = {}, \
            lock_wait_timeout = 5, innodb_lock_wait_timeout = 5, sql_quote_show_create = 1",
            literal(&modes)
        );
        if !connection.is_mariadb && connection.conn.server_version() >= (8, 0, 0) {
            statement.push_str(", information_schema_stats_expiry = 0");
        }
        connection.run(&statement).await?;
        Ok(connection)
    }

    pub async fn open_as_configured(link: &Link) -> Result<Self, AppError> {
        let conn = link.connect().await?;
        let mut connection = Self {
            conn,
            is_mariadb: false,
            max_statement: 0,
        };
        connection.read_settings().await?;
        connection.run("SET NAMES utf8mb4, autocommit = 1").await?;
        Ok(connection)
    }

    async fn read_settings(&mut self) -> Result<String, AppError> {
        let settings = self.query::<3>(SETTINGS, Vec::new()).await?;
        let [modes, version, packet] = settings.into_iter().next().ok_or(ErrorCode::Unexpected)?;
        self.is_mariadb = version.is_some_and(|version| version.contains("MariaDB"));
        let packet: Option<usize> = packet.and_then(|size| size.parse().ok());
        self.max_statement = packet.ok_or(ErrorCode::Unexpected)?.saturating_sub(1024);
        Ok(modes.unwrap_or_default())
    }

    pub async fn close(self) {
        let _ = timeout(CONNECT_TIMEOUT, self.conn.disconnect()).await;
    }

    pub async fn query<const N: usize>(
        &mut self,
        statement: &str,
        values: Vec<Value>,
    ) -> Result<Vec<Fields<N>>, AppError> {
        let rows = self.rows(statement, values).await?;
        rows.into_iter()
            .map(|row| {
                let fields: Vec<_> = row.unwrap_raw().into_iter().map(cell).collect();
                fields.try_into().map_err(|_| ErrorCode::Unexpected.into())
            })
            .collect()
    }

    pub async fn query_all(
        &mut self,
        statement: &str,
        values: Vec<Value>,
    ) -> Result<Vec<Vec<Option<String>>>, AppError> {
        let rows = self.rows(statement, values).await?;
        let read = |row: Row| row.unwrap_raw().into_iter().map(cell).collect();
        Ok(rows.into_iter().map(read).collect())
    }

    pub async fn query_named(
        &mut self,
        statement: &str,
        values: Vec<Value>,
    ) -> Result<Vec<HashMap<String, String>>, AppError> {
        let rows = self.rows(statement, values).await?;
        Ok(rows.into_iter().map(named).collect())
    }

    pub async fn show(&mut self, statement: &str) -> Result<HashMap<String, String>, AppError> {
        let row: Result<Option<Row>, Error> = self.conn.query_first(statement).await;
        let row = row.map_err(|error| while_querying(&error))?;
        Ok(row.map(named).unwrap_or_default())
    }

    async fn rows(&mut self, statement: &str, values: Vec<Value>) -> Result<Vec<Row>, AppError> {
        self.conn
            .exec(statement, values)
            .await
            .map_err(|error| while_querying(&error))
    }

    pub async fn execute(&mut self, statement: &str, values: Vec<Value>) -> Result<u64, AppError> {
        self.conn
            .exec_drop(statement, values)
            .await
            .map_err(|error| while_querying(&error))?;
        Ok(self.conn.affected_rows())
    }

    pub async fn run(&mut self, statement: &str) -> Result<(), AppError> {
        self.try_run(statement)
            .await
            .map_err(|error| while_querying(&error))
    }

    pub async fn try_run(&mut self, statement: &str) -> Result<(), Error> {
        self.conn.query_drop(statement).await
    }

    pub async fn undo(&mut self) -> Result<bool, AppError> {
        let had_kept = self.has_kept_changes().await?;
        self.run("ROLLBACK").await?;
        Ok(had_kept || self.has_kept_changes().await?)
    }

    pub async fn has_kept_changes(&mut self) -> Result<bool, AppError> {
        let warnings: Result<Vec<(String, u16, String)>, Error> =
            self.conn.query("SHOW WARNINGS").await;
        let warnings = warnings.map_err(|error| while_querying(&error))?;
        Ok(warnings.iter().any(|(_, code, _)| *code == KEPT_CHANGES))
    }

    pub fn last_insert_id(&self) -> Option<u64> {
        self.conn.last_insert_id()
    }

    pub fn limited(&self, limit: Duration, selection: &str) -> String {
        if self.is_mariadb {
            let seconds = limit.as_secs_f64();
            format!("SET STATEMENT max_statement_time = {seconds:.3} FOR SELECT {selection}")
        } else {
            let milliseconds = limit.as_millis();
            format!("SELECT /*+ MAX_EXECUTION_TIME({milliseconds}) */ {selection}")
        }
    }
}

fn named(row: Row) -> HashMap<String, String> {
    let columns = row.columns();
    let names = columns
        .iter()
        .map(|column| column.name_str().to_ascii_lowercase());
    names
        .zip(row.unwrap_raw())
        .filter_map(|(name, value)| Some((name, cell(value)?)))
        .collect()
}

fn cell(value: Option<Value>) -> Option<String> {
    value.and_then(text)
}

fn session_modes(server_modes: &str) -> String {
    let mut modes: Vec<_> = server_modes
        .split(',')
        .filter(|mode| KEPT_MODES.contains(mode))
        .collect();
    if !modes.contains(&"STRICT_ALL_TABLES") {
        modes.push("STRICT_ALL_TABLES");
    }
    modes.join(",")
}

impl Pool {
    pub fn new(link: Link, first: Option<Connection>) -> Arc<Self> {
        Arc::new(Self {
            link,
            permits: Arc::new(Semaphore::new(MAX_CLIENTS)),
            idle: Mutex::new(first.into_iter().collect()),
        })
    }

    pub async fn begin(self: &Arc<Self>) -> Result<Lease, AppError> {
        self.lease(BEGIN).await
    }

    pub async fn begin_unwrapped(self: &Arc<Self>) -> Result<Lease, AppError> {
        self.lease(BEGIN_UNWRAPPED).await
    }

    pub async fn close(&self) -> Option<OwnedSemaphorePermit> {
        let all = self.permits.clone().acquire_many_owned(MAX_CLIENTS as u32);
        let permits = timeout(CLOSE_TIMEOUT, all).await;
        let idle = mem::take(&mut *lock(&self.idle));
        join_all(idle.into_iter().map(Connection::close)).await;
        permits.ok()?.ok()
    }

    async fn lease(self: &Arc<Self>, start: &str) -> Result<Lease, AppError> {
        let permit = timeout(CONNECT_TIMEOUT, self.permits.clone().acquire_owned())
            .await
            .map_err(|_| ErrorCode::TimedOut)?
            .map_err(|_| ErrorCode::Unexpected)?;
        let mut lease = Lease {
            pool: self.clone(),
            connection: None,
            permit: Some(permit),
        };
        loop {
            let idle = lock(&self.idle).pop();
            let is_new = idle.is_none();
            lease.connection = Some(match idle {
                Some(connection) => connection,
                None => Connection::open(&self.link).await?,
            });
            match lease.try_run(start).await {
                Ok(()) => return Ok(lease),
                Err(error) if is_new => return Err(while_querying(&error)),
                Err(_) => {}
            }
        }
    }
}

impl Lease {
    pub async fn finish<T>(mut self, result: Result<T, AppError>) -> Result<T, AppError> {
        let result = match result {
            Ok(value) => {
                self.run("COMMIT").await?;
                Ok(value)
            }
            Err(error) => match self.undo().await {
                Ok(true) => Err(not_undone(error)),
                Ok(false) => Err(error),
                Err(_) => return Err(error),
            },
        };
        self.release();
        result
    }

    pub fn release(mut self) {
        lock(&self.pool.idle).extend(self.connection.take());
    }
}

impl Deref for Lease {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        self.connection.as_ref().expect("a lease has a connection")
    }
}

impl DerefMut for Lease {
    fn deref_mut(&mut self) -> &mut Connection {
        self.connection.as_mut().expect("a lease has a connection")
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(connection) = self.connection.take() {
            abandon(self.pool.link.clone(), connection, self.permit.take());
        }
    }
}

pub fn abandon(link: Link, connection: Connection, permit: Option<OwnedSemaphorePermit>) {
    let Ok(runtime) = Handle::try_current() else {
        return;
    };
    runtime.spawn(async move {
        let id = connection.conn.id();
        drop(connection);
        if let Ok(mut conn) = link.connect().await {
            let _ = timeout(CONNECT_TIMEOUT, conn.query_drop(format!("KILL {id}"))).await;
        }
        drop(permit);
    });
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_modes_that_guard_data() {
        let cases = [
            ("", "STRICT_ALL_TABLES"),
            ("ANSI_QUOTES,NO_BACKSLASH_ESCAPES", "STRICT_ALL_TABLES"),
            (
                "NO_ZERO_DATE,ANSI,PIPES_AS_CONCAT",
                "NO_ZERO_DATE,STRICT_ALL_TABLES",
            ),
            ("STRICT_ALL_TABLES", "STRICT_ALL_TABLES"),
        ];

        for (server, expected) in cases {
            assert_eq!(session_modes(server), expected, "{server}");
        }
    }
}
