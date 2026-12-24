use ig_core::{AppError, CommandReply};

use crate::containers::{connection::registry::Registry, redis::routes::DatabaseParams};

pub async fn run(
    registry: &Registry,
    database: &DatabaseParams,
    command: &str,
) -> Result<CommandReply, AppError> {
    let driver = registry.redis(&database.connection_id)?;
    driver.run_command(database.database, command).await
}
