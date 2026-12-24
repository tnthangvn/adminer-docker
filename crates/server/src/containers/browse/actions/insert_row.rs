use ig_core::{AppError, InsertedRow, RowValues};

use crate::containers::{browse::row_routes::TableParams, connection::registry::Registry};

pub async fn run(
    registry: &Registry,
    table: &TableParams,
    values: &RowValues,
) -> Result<InsertedRow, AppError> {
    let driver = &registry.find(&table.connection_id)?.driver;
    driver.insert_row(table.path(), values).await
}
