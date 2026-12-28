use axum::body::Body;
use ig_core::{AppError, ArchiveContents};

use crate::containers::{connection::registry::Registry, transfer::upload::Upload};

pub async fn run(
    registry: &Registry,
    id: &str,
    body: Body,
) -> Result<Option<ArchiveContents>, AppError> {
    let driver = registry.sql(id)?;
    let mut upload = Upload::new(body);
    let contents = driver.read_archive(&mut upload).await;
    upload.discard_rest().await;
    contents
}
