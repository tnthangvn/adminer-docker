use ig_core::{Affected, AppError, RowUpdate};

use crate::containers::{browse::row_routes::TableParams, connection::registry::Registry};

pub async fn run(
    registry: &Registry,
    table: &TableParams,
    update: &RowUpdate,
) -> Result<Affected, AppError> {
    let driver = &registry.find(&table.connection_id)?.driver;
    driver.update_rows(table.path(), update).await
}
