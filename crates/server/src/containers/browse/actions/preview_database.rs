use ig_core::{AppError, DatabaseDraft, DatabasePreview};

use crate::containers::connection::registry::Registry;

pub async fn run(
    registry: &Registry,
    id: &str,
    draft: &DatabaseDraft,
) -> Result<DatabasePreview, AppError> {
    registry.sql(id)?.preview_database(draft).await
}
