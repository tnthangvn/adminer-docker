use axum::body::Body;
use ig_core::{AppError, ImportedRows, RowImport, TablePath};

use crate::containers::{connection::registry::Registry, transfer::upload::Upload};

pub async fn run(
    registry: &Registry,
    id: &str,
    table: TablePath<'_>,
    options: &RowImport,
    body: Body,
) -> Result<ImportedRows, AppError> {
    let driver = registry.sql(id)?;
    let mut upload = Upload::new(body);
    let imported = driver.import_rows(table, options, &mut upload).await;
    upload.discard_rest().await;
    imported
}
