use ig_core::{AppError, KeyPage, KeySearch};

use crate::containers::{connection::registry::Registry, redis::routes::DatabaseParams};

pub async fn run(
    registry: &Registry,
    database: &DatabaseParams,
    search: &KeySearch,
) -> Result<KeyPage, AppError> {
    let driver = registry.redis(&database.connection_id)?;
    driver.search_keys(database.database, search).await
}
