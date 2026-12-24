use ig_core::{AppError, Database};

use crate::containers::connection::registry::Registry;

pub async fn run(registry: &Registry, id: &str) -> Result<Vec<Database>, AppError> {
    registry.find(id)?.driver.databases().await
}
