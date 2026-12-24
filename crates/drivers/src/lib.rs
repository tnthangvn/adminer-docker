#[cfg(feature = "postgres")]
mod address;
#[cfg(feature = "postgres")]
mod postgres;

use std::sync::Arc;

use ig_core::{AppError, SqlDriver, System};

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
    match system {
        #[cfg(feature = "postgres")]
        System::Postgresql => postgres::open(login).await,
        #[cfg(not(feature = "postgres"))]
        System::Postgresql => {
            drop(login);
            Err(ig_core::ErrorCode::RequestInvalid.into())
        }
    }
}
