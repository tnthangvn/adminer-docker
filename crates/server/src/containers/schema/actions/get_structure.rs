use ig_core::{AppError, Structure, TablePath};

use crate::containers::connection::registry::Registry;

pub async fn run(
    registry: &Registry,
    id: &str,
    table: TablePath<'_>,
) -> Result<Structure, AppError> {
    registry.sql(id)?.structure(table).await
}
