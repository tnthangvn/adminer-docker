use ig_core::AppError;

use crate::containers::{alter::routes::SchemaPath, connection::registry::Registry};

pub async fn run(registry: &Registry, path: &SchemaPath, cascade: bool) -> Result<(), AppError> {
    let driver = registry.sql(&path.connection_id)?;
    driver
        .drop_schema(&path.database, &path.schema, cascade)
        .await
}
