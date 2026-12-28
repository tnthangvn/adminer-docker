use ig_core::{AppError, ErrorCode, ExportScope, LeftOut};

use crate::containers::connection::registry::Registry;

pub async fn run(
    registry: &Registry,
    id: &str,
    database: &str,
    scope: &ExportScope,
) -> Result<LeftOut, AppError> {
    if scope.tables.is_empty() && !scope.everything && !scope.whole_database {
        return Err(ErrorCode::RequestInvalid.into());
    }
    registry.sql(id)?.left_out(database, scope).await
}
