use ig_core::{AppError, TableMove};

use crate::containers::{alter::routes::SchemaPath, connection::registry::Registry};

pub async fn run(
    registry: &Registry,
    path: &SchemaPath,
    request: &TableMove,
) -> Result<(), AppError> {
    let driver = registry.sql(&path.connection_id)?;
    driver
        .move_tables(&path.database, &path.schema, request)
        .await
}
