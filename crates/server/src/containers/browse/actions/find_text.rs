use ig_core::{AppError, ErrorCode, TextMatches};

use crate::containers::{
    browse::row_routes::{SchemaParams, TextSearch},
    connection::registry::Registry,
};

pub async fn run(
    registry: &Registry,
    path: &SchemaParams,
    search: &TextSearch,
) -> Result<TextMatches, AppError> {
    if search.text.is_empty() || search.limit_per_table == 0 {
        return Err(ErrorCode::RequestInvalid.into());
    }
    let driver = &registry.find(&path.connection_id)?.driver;
    driver
        .find_text(
            &path.database,
            &path.schema,
            &search.text,
            search.limit_per_table,
        )
        .await
}
