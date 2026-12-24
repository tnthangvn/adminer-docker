use axum::body::Bytes;
use ig_core::{Affected, AppError, RowKey};

use crate::containers::{browse::row_routes::TableParams, connection::registry::Registry};

pub async fn run(
    registry: &Registry,
    table: &TableParams,
    key: &RowKey,
    column: &str,
    version: &str,
    content: Bytes,
) -> Result<Affected, AppError> {
    let driver = registry.sql(&table.connection_id)?;
    let cell = table.cell(key, column);
    driver.write_file(cell, version, content).await
}
