use ig_core::{Affected, AppError, RedisText};

use crate::containers::{connection::registry::Registry, redis::routes::DatabaseParams};

pub async fn run(
    registry: &Registry,
    database: &DatabaseParams,
    keys: &[RedisText],
) -> Result<Affected, AppError> {
    let driver = registry.redis(&database.connection_id)?;
    driver.delete_keys(database.database, keys).await
}
