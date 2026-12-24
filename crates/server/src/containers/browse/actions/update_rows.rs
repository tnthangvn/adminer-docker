use ig_core::{Affected, AppError, RowUpdate};

use crate::containers::{
    browse::{limits::check_values, row_routes::TableParams},
    connection::registry::Registry,
};

pub async fn run(
    registry: &Registry,
    table: &TableParams,
    update: &RowUpdate,
) -> Result<Affected, AppError> {
    check_values(&update.values)?;
    let driver = registry.sql(&table.connection_id)?;
    driver.update_rows(table.path(), update).await
}
