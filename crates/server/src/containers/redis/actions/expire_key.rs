use ig_core::{AppError, KeyExpiry};

use crate::containers::{connection::registry::Registry, redis::routes::DatabaseParams};

pub async fn run(
    registry: &Registry,
    database: &DatabaseParams,
    expiry: &KeyExpiry,
) -> Result<(), AppError> {
    let driver = registry.redis(&database.connection_id)?;
    driver.expire_key(database.database, expiry).await
}
