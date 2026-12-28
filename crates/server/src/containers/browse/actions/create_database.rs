use ig_core::{AppError, ApprovedDatabase, Database};

use crate::containers::connection::registry::Registry;

pub async fn run(
    registry: &Registry,
    id: &str,
    approved: &ApprovedDatabase,
) -> Result<Database, AppError> {
    registry.sql(id)?.create_database(approved).await
}
