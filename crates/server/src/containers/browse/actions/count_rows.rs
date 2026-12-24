use ig_core::{AppError, Filter, RowCount};

use crate::containers::{browse::row_routes::TableParams, connection::registry::Registry};

pub async fn run(
    registry: &Registry,
    table: &TableParams,
    filters: &[Filter],
) -> Result<RowCount, AppError> {
    let driver = &registry.find(&table.connection_id)?.driver;
    driver.count_rows(table.path(), filters).await
}
