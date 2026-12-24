use ig_core::{AppError, RowCells, RowKey};

use crate::containers::{browse::row_routes::TableParams, connection::registry::Registry};

pub async fn run(
    registry: &Registry,
    table: &TableParams,
    key: &RowKey,
) -> Result<RowCells, AppError> {
    let driver = &registry.find(&table.connection_id)?.driver;
    driver.get_row(table.path(), key).await
}
