use ig_core::{AppError, Schema};

use crate::containers::connection::registry::Registry;

pub async fn run(registry: &Registry, id: &str, database: &str) -> Result<Vec<Schema>, AppError> {
    registry.find(id)?.driver.schemas(database).await
}
