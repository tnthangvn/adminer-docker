use ig_core::{AppError, TableChange, TableChangePreview};

use crate::containers::{alter::routes::SchemaPath, connection::registry::Registry};

pub async fn run(
    registry: &Registry,
    path: &SchemaPath,
    change: &TableChange,
) -> Result<TableChangePreview, AppError> {
    let driver = registry.sql(&path.connection_id)?;
    driver
        .preview_table_change(&path.database, &path.schema, change)
        .await
}
