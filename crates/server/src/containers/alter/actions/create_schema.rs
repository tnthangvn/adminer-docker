use ig_core::AppError;

use crate::containers::connection::registry::Registry;

pub async fn run(
    registry: &Registry,
    id: &str,
    database: &str,
    name: &str,
) -> Result<(), AppError> {
    registry.sql(id)?.create_schema(database, name).await
}
