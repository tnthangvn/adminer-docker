use ig_core::{AppError, InsertedRow, RowValues};

use crate::containers::{
    browse::{limits::check_values, row_routes::TableParams},
    connection::registry::Registry,
};

pub async fn run(
    registry: &Registry,
    table: &TableParams,
    values: &RowValues,
) -> Result<InsertedRow, AppError> {
    check_values(values)?;
    let driver = registry.sql(&table.connection_id)?;
    driver.insert_row(table.path(), values).await
}
