use ig_core::{AppError, RedisOverview};

use crate::containers::connection::registry::Registry;

pub async fn run(registry: &Registry, id: &str) -> Result<RedisOverview, AppError> {
    registry.redis(id)?.overview().await
}
