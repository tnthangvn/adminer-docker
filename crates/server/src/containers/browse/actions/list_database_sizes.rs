use ig_core::{AppError, DatabaseSize};

use crate::containers::connection::registry::Registry;

pub async fn run(registry: &Registry, id: &str) -> Result<Vec<DatabaseSize>, AppError> {
    registry.sql(id)?.database_sizes().await
}
