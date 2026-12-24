use ig_core::{AppError, FileVersion, RowKey};

use crate::containers::{browse::row_routes::TableParams, connection::registry::Registry};

pub async fn run(
    registry: &Registry,
    table: &TableParams,
    key: &RowKey,
    column: &str,
) -> Result<FileVersion, AppError> {
    let driver = registry.sql(&table.connection_id)?;
    driver.file_version(table.cell(key, column)).await
}
