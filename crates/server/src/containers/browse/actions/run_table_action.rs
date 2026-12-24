use ig_core::{ActionResults, AppError, TableAction};

use crate::containers::{browse::row_routes::SchemaParams, connection::registry::Registry};

pub async fn run(
    registry: &Registry,
    path: &SchemaParams,
    action: &TableAction,
) -> Result<ActionResults, AppError> {
    let driver = &registry.find(&path.connection_id)?.driver;
    driver
        .run_table_action(&path.database, &path.schema, action)
        .await
}
