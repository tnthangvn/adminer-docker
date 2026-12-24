use ig_core::{AppError, TableColumns};

use crate::containers::{browse::row_routes::TableParams, connection::registry::Registry};

pub async fn run(registry: &Registry, table: &TableParams) -> Result<TableColumns, AppError> {
    let driver = &registry.find(&table.connection_id)?.driver;
    driver.columns(table.path()).await
}
