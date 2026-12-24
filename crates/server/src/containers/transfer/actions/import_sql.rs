use axum::body::Body;
use ig_core::{AppError, SqlImport, SqlImportReport};

use crate::containers::{connection::registry::Registry, transfer::upload::Upload};

pub async fn run(
    registry: &Registry,
    id: &str,
    database: &str,
    options: &SqlImport,
    body: Body,
) -> Result<SqlImportReport, AppError> {
    let driver = registry.sql(id)?;
    let mut upload = Upload::new(body);
    let report = driver.import_sql(database, options, &mut upload).await;
    upload.discard_rest().await;
    report
}
