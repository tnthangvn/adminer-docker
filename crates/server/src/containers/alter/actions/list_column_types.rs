use ig_core::{AppError, ColumnTypes};

use crate::containers::connection::registry::Registry;

pub async fn run(registry: &Registry, id: &str, database: &str) -> Result<ColumnTypes, AppError> {
    registry.sql(id)?.column_types(database).await
}
