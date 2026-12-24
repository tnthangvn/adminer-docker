use ig_core::{AppError, KeyWrite};

use crate::containers::{connection::registry::Registry, redis::routes::DatabaseParams};

pub async fn run(
    registry: &Registry,
    database: &DatabaseParams,
    write: &KeyWrite,
) -> Result<(), AppError> {
    let driver = registry.redis(&database.connection_id)?;
    driver.set_key(database.database, write).await
}
