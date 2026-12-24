use ig_core::{AppError, SchemaGraph};

use crate::containers::connection::registry::Registry;

pub async fn run(
    registry: &Registry,
    id: &str,
    database: &str,
    schema: &str,
) -> Result<SchemaGraph, AppError> {
    registry.find(id)?.driver.graph(database, schema).await
}
