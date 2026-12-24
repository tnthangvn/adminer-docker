use ig_core::{AppError, RowCells, RowKey};

use crate::containers::{browse::row_routes::TableParams, connection::registry::Registry};

pub async fn run(
    registry: &Registry,
    table: &TableParams,
    key: &RowKey,
    binary_limit: Option<u32>,
) -> Result<RowCells, AppError> {
    let driver = registry.sql(&table.connection_id)?;
    match binary_limit {
        Some(limit) => driver.get_row_start(table.path(), key, limit).await,
        None => driver.get_row(table.path(), key).await,
    }
}
