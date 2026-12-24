use ig_core::{AppError, KeyContent, KeyRead};

use crate::containers::{connection::registry::Registry, redis::routes::DatabaseParams};

pub async fn run(
    registry: &Registry,
    database: &DatabaseParams,
    read: &KeyRead,
) -> Result<KeyContent, AppError> {
    let driver = registry.redis(&database.connection_id)?;
    driver.get_key(database.database, read).await
}
