use ig_core::{AppError, QueryPlace};

use crate::containers::connection::registry::Registry;

pub async fn run(registry: &Registry, id: &str) -> Result<QueryPlace, AppError> {
    registry.sql(id)?.query_place().await
}
