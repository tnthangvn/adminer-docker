use ig_core::{AppError, DatabaseOptions};

use crate::containers::connection::registry::Registry;

pub async fn run(registry: &Registry, id: &str) -> Result<DatabaseOptions, AppError> {
    registry.sql(id)?.database_options().await
}
