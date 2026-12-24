use ig_core::{AppError, Table};

use crate::containers::connection::registry::Registry;

pub async fn run(
    registry: &Registry,
    id: &str,
    database: &str,
    schema: &str,
) -> Result<Vec<Table>, AppError> {
    registry.find(id)?.driver.tables(database, schema).await
}
