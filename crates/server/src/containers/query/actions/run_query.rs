use ig_core::{AppError, ErrorCode, QueryRequest, QueryResults};

use crate::containers::connection::registry::Registry;

const MAX_ROWS: u32 = 10_000;

pub async fn run(
    registry: &Registry,
    id: &str,
    database: Option<&str>,
    request: &QueryRequest,
) -> Result<QueryResults, AppError> {
    if !(1..=MAX_ROWS).contains(&request.row_limit) || request.query_id.is_empty() {
        return Err(ErrorCode::RequestInvalid.into());
    }
    registry.sql(id)?.run_query(database, request).await
}
