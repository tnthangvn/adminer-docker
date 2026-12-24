use ig_core::{AppError, KeyRename};

use crate::containers::{connection::registry::Registry, redis::routes::DatabaseParams};

pub async fn run(
    registry: &Registry,
    database: &DatabaseParams,
    rename: &KeyRename,
) -> Result<(), AppError> {
    let driver = registry.redis(&database.connection_id)?;
    driver.rename_key(database.database, rename).await
}
