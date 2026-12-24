#[cfg(any(feature = "mysql", feature = "postgres", feature = "redis"))]
mod address;
#[cfg(any(feature = "mysql", feature = "postgres", feature = "sqlite"))]
mod common;
#[cfg(feature = "mysql")]
mod mysql;
#[cfg(feature = "postgres")]
mod postgres;
#[cfg(feature = "redis")]
mod redis;
#[cfg(feature = "sqlite")]
mod sqlite;
mod stream;
#[cfg(any(feature = "postgres", feature = "redis"))]
mod tls;
#[cfg(any(feature = "mysql", feature = "postgres", feature = "sqlite"))]
mod transfer;

use std::sync::Arc;

use ig_core::{AppError, ErrorCode, RedisDriver, SqlDriver, System};

#[cfg(feature = "sqlite")]
pub use sqlite::locate as locate_sqlite_file;
pub use stream::{Dialer, Stream};

pub struct Login {
    pub server: String,
    pub username: String,
    pub password: String,
    pub database: Option<String>,
}

pub struct Session {
    pub server: String,
    pub driver: Driver,
}

#[derive(Clone)]
pub enum Driver {
    Sql(Arc<dyn SqlDriver>),
    Redis(Arc<dyn RedisDriver>),
}

impl Driver {
    pub fn sql(&self) -> Result<Arc<dyn SqlDriver>, ErrorCode> {
        match self {
            Self::Sql(driver) => Ok(driver.clone()),
            Self::Redis(_) => Err(ErrorCode::Unsupported),
        }
    }

    pub fn redis(&self) -> Result<Arc<dyn RedisDriver>, ErrorCode> {
        match self {
            Self::Redis(driver) => Ok(driver.clone()),
            Self::Sql(_) => Err(ErrorCode::Unsupported),
        }
    }

    pub async fn wait_until_connected(&self) {
        match self {
            Self::Sql(driver) => driver.wait_until_connected().await,
            Self::Redis(driver) => driver.wait_until_connected().await,
        }
    }
}

pub async fn open(system: System, login: Login) -> Result<Session, AppError> {
    open_through(system, login, None).await
}

pub async fn open_through(
    system: System,
    login: Login,
    dialer: Option<Arc<dyn Dialer>>,
) -> Result<Session, AppError> {
    match system {
        #[cfg(feature = "mysql")]
        System::Mysql => mysql::open(login, dialer).await,
        #[cfg(feature = "postgres")]
        System::Postgresql => postgres::open(login, dialer).await,
        #[cfg(feature = "redis")]
        System::Redis => redis::open(login, dialer).await,
        #[cfg(feature = "sqlite")]
        System::Sqlite => sqlite::open(login, dialer).await,
        #[cfg(not(all(
            feature = "mysql",
            feature = "postgres",
            feature = "redis",
            feature = "sqlite"
        )))]
        _ => {
            drop((login, dialer));
            Err(ErrorCode::RequestInvalid.into())
        }
    }
}
