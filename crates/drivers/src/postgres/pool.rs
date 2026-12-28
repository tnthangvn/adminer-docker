use std::{
    ops::Deref,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use ig_core::{AppError, ErrorCode};
use tokio::{
    runtime::Handle,
    sync::{OwnedSemaphorePermit, Semaphore},
    time::timeout,
};
use tokio_postgres::{Client, error::Severity};

use super::{errors, link::Link};

const MAX_CLIENTS: usize = 5;
const CLOSE_TIMEOUT: Duration = Duration::from_secs(3);
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const BEGIN: &str = "BEGIN; SET LOCAL lock_timeout = '5s'";
const BEGIN_UNWRAPPED: &str = "SET lock_timeout = '5s'";
const END_UNWRAPPED: &str = "RESET lock_timeout";

pub struct Connection {
    client: Client,
    warning: Arc<Mutex<Option<String>>>,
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
        let warning: Arc<Mutex<Option<String>>> = Arc::default();
        let received = warning.clone();
        let client = link
            .connect(move |notice| {
                if notice.parsed_severity() == Some(Severity::Warning) {
                    *lock(&received) = Some(notice.message().to_owned());
                }
            })
            .await?;
        Ok(Self { client, warning })
    }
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

    pub fn release_idle(&self) {
        lock(&self.idle).clear();
    }

    pub async fn close(&self) -> Option<OwnedSemaphorePermit> {
        let all = self.permits.clone().acquire_many_owned(MAX_CLIENTS as u32);
        let permits = timeout(CLOSE_TIMEOUT, all).await;
        lock(&self.idle).clear();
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
            match lease.batch_execute(start).await {
                Ok(()) => return Ok(lease),
                Err(error) if is_new => return Err(errors::while_querying(&error)),
                Err(_) => {}
            }
        }
    }
}

impl Lease {
    pub async fn finish<T>(self, result: Result<T, AppError>) -> Result<T, AppError> {
        let end = if result.is_ok() { "COMMIT" } else { "ROLLBACK" };
        let ended = self.end(end).await;
        result.and_then(|value| ended.map(|()| value))
    }

    pub async fn finish_unwrapped(self) -> Result<(), AppError> {
        self.end(END_UNWRAPPED).await
    }

    pub fn database(&self) -> &str {
        self.pool.link.database()
    }

    pub fn take_warning(&self) -> Option<String> {
        lock(&self.connection().warning).take()
    }

    async fn end(mut self, statement: &str) -> Result<(), AppError> {
        self.batch_execute(statement)
            .await
            .map_err(|error| errors::while_querying(&error))?;
        lock(&self.pool.idle).extend(self.connection.take());
        Ok(())
    }

    fn connection(&self) -> &Connection {
        self.connection.as_ref().expect("a lease has a connection")
    }
}

impl Deref for Lease {
    type Target = Client;

    fn deref(&self) -> &Client {
        &self.connection().client
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let Some(connection) = self.connection.take() else {
            return;
        };
        let Ok(runtime) = Handle::try_current() else {
            return;
        };
        let permit = self.permit.take();
        let link = self.pool.link.clone();
        runtime.spawn(async move {
            let running = connection.client.cancel_token();
            drop(connection);
            link.cancel(running).await;
            drop(permit);
        });
    }
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
