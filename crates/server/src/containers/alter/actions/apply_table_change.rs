use ig_core::{AppError, AppliedTableChange, ApprovedTableChange};

use crate::containers::{alter::routes::SchemaPath, connection::registry::Registry};

pub async fn run(
    registry: &Registry,
    path: &SchemaPath,
    approved: &ApprovedTableChange,
) -> Result<AppliedTableChange, AppError> {
    let driver = registry.sql(&path.connection_id)?;
    driver
        .apply_table_change(&path.database, &path.schema, approved)
        .await
}
