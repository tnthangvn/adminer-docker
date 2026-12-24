use ig_core::{AppError, TableColumns};

use crate::containers::{browse::row_routes::TableParams, connection::registry::Registry};

pub async fn run(registry: &Registry, table: &TableParams) -> Result<TableColumns, AppError> {
    let driver = registry.sql(&table.connection_id)?;
    driver.columns(table.path()).await
}
