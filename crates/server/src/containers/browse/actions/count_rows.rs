use ig_core::{AppError, Filter, RowCount};

use crate::containers::{
    browse::{limits::check_filters, row_routes::TableParams},
    connection::registry::Registry,
};

pub async fn run(
    registry: &Registry,
    table: &TableParams,
    filters: &[Filter],
) -> Result<RowCount, AppError> {
    check_filters(filters)?;
    let driver = registry.sql(&table.connection_id)?;
    driver.count_rows(table.path(), filters).await
}
