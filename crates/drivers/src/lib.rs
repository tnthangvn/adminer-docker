#[cfg(any(feature = "postgres", feature = "redis"))]
mod address;
#[cfg(feature = "postgres")]
mod postgres;
#[cfg(feature = "redis")]
mod redis;
mod stream;
#[cfg(feature = "redis")]
mod tls;

use std::sync::Arc;

use ig_core::{AppError, SqlDriver, System};

pub use stream::{Dialer, Stream};

pub struct Login {
    pub server: String,
    pub username: String,
    pub password: String,
    pub database: Option<String>,
}

pub struct Session {
    pub server: String,
    pub driver: Arc<dyn SqlDriver>,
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
        #[cfg(feature = "postgres")]
        System::Postgresql => postgres::open(login, dialer).await,
        #[cfg(not(feature = "postgres"))]
        System::Postgresql => {
            drop((login, dialer));
            Err(ig_core::ErrorCode::RequestInvalid.into())
        }
    }
}

#[cfg(feature = "redis")]
pub struct RedisSession {
    pub server: String,
    pub driver: Arc<dyn ig_core::RedisDriver>,
}

#[cfg(feature = "redis")]
pub async fn open_redis(
    login: Login,
    dialer: Option<Arc<dyn Dialer>>,
) -> Result<RedisSession, AppError> {
    redis::open(login, dialer).await
}
