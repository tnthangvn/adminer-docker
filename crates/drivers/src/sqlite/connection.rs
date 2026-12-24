use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use ig_core::{AppError, ColumnKind, ErrorCode};
use rusqlite::{
    Connection, InterruptHandle, OpenFlags,
    config::DbConfig,
    ffi::SQLITE_ATTACH,
    functions::FunctionFlags,
    hooks::{AuthAction, AuthContext, Authorization},
};
use tokio::{
    runtime::Handle,
    sync::Semaphore,
    task::{JoinHandle, spawn_blocking},
    time::{sleep, timeout},
};

use super::{
    errors::{from_sqlite, refused},
    value::display,
};

const MAX_CONNECTIONS: usize = 5;
const PERMIT_TIMEOUT: Duration = Duration::from_secs(10);
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);
const INTERRUPT_INTERVAL: Duration = Duration::from_millis(50);

pub const CONTAINS: &str = "ig_contains";
pub const STARTS_WITH: &str = "ig_starts_with";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    Rebuild,
    Unwrapped,
}

#[derive(Clone)]
pub struct File {
    path: PathBuf,
    permits: Arc<Semaphore>,
}

struct Running<T: Send + 'static> {
    task: Option<(JoinHandle<Result<T, AppError>>, InterruptHandle)>,
    is_cancelled: Arc<AtomicBool>,
}

pub struct Steps(Arc<AtomicBool>);

impl Steps {
    pub fn check(&self) -> Result<(), AppError> {
        if self.0.load(Ordering::Relaxed) {
            return Err(ErrorCode::QueryCancelled.into());
        }
        Ok(())
    }
}

impl File {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            permits: Arc::new(Semaphore::new(MAX_CONNECTIONS)),
        }
    }

    pub async fn run<T: Send + 'static>(
        &self,
        access: Access,
        work: impl FnOnce(&Connection) -> Result<T, AppError> + Send + 'static,
    ) -> Result<T, AppError> {
        self.run_steps(access, |connection, _| work(connection))
            .await
    }

    pub async fn run_steps<T: Send + 'static>(
        &self,
        access: Access,
        work: impl FnOnce(&Connection, &Steps) -> Result<T, AppError> + Send + 'static,
    ) -> Result<T, AppError> {
        let permit = timeout(PERMIT_TIMEOUT, self.permits.clone().acquire_owned())
            .await
            .map_err(|_| ErrorCode::TimedOut)?
            .map_err(|_| ErrorCode::Unexpected)?;
        let path = self.path.clone();
        let connection = spawn_blocking(move || open(&path))
            .await
            .map_err(|_| ErrorCode::Unexpected)??;
        let interrupt = connection.get_interrupt_handle();
        let is_cancelled = Arc::new(AtomicBool::new(false));
        let steps = Steps(is_cancelled.clone());
        let task = spawn_blocking(move || {
            let _permit = permit;
            perform(&connection, access, work, &steps)
        });
        let running = Running {
            task: Some((task, interrupt)),
            is_cancelled,
        };
        running.finish().await
    }
}

impl<T: Send + 'static> Running<T> {
    async fn finish(mut self) -> Result<T, AppError> {
        let Some((task, _)) = &mut self.task else {
            return Err(ErrorCode::Unexpected.into());
        };
        let result = task.await;
        self.task = None;
        result.map_err(|_| ErrorCode::Unexpected)?
    }
}

impl<T: Send + 'static> Drop for Running<T> {
    fn drop(&mut self) {
        let (Some((mut task, interrupt)), Ok(runtime)) = (self.task.take(), Handle::try_current())
        else {
            return;
        };
        self.is_cancelled.store(true, Ordering::Relaxed);
        runtime.spawn(async move {
            loop {
                interrupt.interrupt();
                if timeout(INTERRUPT_INTERVAL, &mut task).await.is_ok() {
                    break;
                }
            }
        });
    }
}

pub fn check(path: &Path) -> Result<(), AppError> {
    let details = fs::metadata(path).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => ErrorCode::FileNotFound.into(),
        _ => refused(error.to_string()),
    })?;
    if !details.is_file() {
        return Err(ErrorCode::FileNotADatabase.into());
    }
    Ok(())
}

pub fn open(path: &Path) -> Result<Connection, AppError> {
    check(path)?;
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let mut connection = Connection::open_with_flags(path, flags).map_err(from_sqlite)?;
    prepare(&mut connection).map_err(from_sqlite)?;
    Ok(connection)
}

pub fn prepare(connection: &mut Connection) -> rusqlite::Result<()> {
    connection.authorizer(Some(|context: AuthContext<'_>| match context.action {
        AuthAction::Attach { filename: "" } => Authorization::Allow,
        AuthAction::Attach { .. }
        | AuthAction::Unknown {
            code: SQLITE_ATTACH,
            ..
        } => Authorization::Deny,
        AuthAction::Function { function_name }
            if function_name.eq_ignore_ascii_case("load_extension") =>
        {
            Authorization::Deny
        }
        _ => Authorization::Allow,
    }))?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_FKEY, true)?;
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_DQS_DML, false)?;
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
    add_text_test(connection, CONTAINS, |text, wanted| text.contains(wanted))?;
    add_text_test(connection, STARTS_WITH, |text, wanted| {
        text.starts_with(wanted)
    })
}

fn add_text_test(
    connection: &Connection,
    name: &str,
    test: impl Fn(&str, &str) -> bool + Send + 'static,
) -> rusqlite::Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8
        | FunctionFlags::SQLITE_DETERMINISTIC
        | FunctionFlags::SQLITE_DIRECTONLY;
    connection.create_scalar_function(name, 2, flags, move |context| {
        let text = display(context.get_raw(0), ColumnKind::Other, usize::MAX);
        let wanted = context.get_raw(1).as_str()?;
        Ok(text.map(|cell| test(&cell.text.to_lowercase(), wanted)))
    })
}

fn perform<T>(
    connection: &Connection,
    access: Access,
    work: impl FnOnce(&Connection, &Steps) -> Result<T, AppError>,
    steps: &Steps,
) -> Result<T, AppError> {
    let begin = match access {
        Access::Read => "BEGIN",
        Access::Write => "BEGIN IMMEDIATE",
        Access::Rebuild => "PRAGMA foreign_keys = OFF; BEGIN IMMEDIATE",
        Access::Unwrapped => return work(connection, steps),
    };
    connection.execute_batch(begin).map_err(from_sqlite)?;
    let value = work(connection, steps)?;
    steps.check()?;
    connection.execute_batch("COMMIT").map_err(from_sqlite)?;
    Ok(value)
}

pub fn within<T>(connection: &Connection, limit: Duration, work: impl FnOnce() -> T) -> T {
    let interrupt = connection.get_interrupt_handle();
    let runtime = Handle::current();
    let timer = runtime.spawn(async move {
        sleep(limit).await;
        loop {
            interrupt.interrupt();
            sleep(INTERRUPT_INTERVAL).await;
        }
    });
    let result = work();
    timer.abort();
    let _ = runtime.block_on(timer);
    result
}
