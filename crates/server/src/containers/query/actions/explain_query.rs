use ig_core::{AppError, ExplainRequest, QueryPlan};

use crate::containers::connection::registry::Registry;

pub async fn run(
    registry: &Registry,
    id: &str,
    database: Option<&str>,
    request: &ExplainRequest,
) -> Result<QueryPlan, AppError> {
    registry.sql(id)?.explain(database, request).await
}
