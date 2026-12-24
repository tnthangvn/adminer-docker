use ig_core::{Affected, AppError, KeyPatch};

use crate::containers::{connection::registry::Registry, redis::routes::DatabaseParams};

pub async fn run(
    registry: &Registry,
    database: &DatabaseParams,
    patch: &KeyPatch,
) -> Result<Affected, AppError> {
    let driver = registry.redis(&database.connection_id)?;
    driver.patch_key(database.database, patch).await
}
