use ig_core::{Affected, AppError, RowKey};

use crate::containers::{browse::row_routes::TableParams, connection::registry::Registry};

pub async fn run(
    registry: &Registry,
    table: &TableParams,
    keys: &[RowKey],
) -> Result<Affected, AppError> {
    let driver = &registry.find(&table.connection_id)?.driver;
    driver.delete_rows(table.path(), keys).await
}
