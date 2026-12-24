use ig_core::ErrorCode;

use crate::containers::connection::{registry::Registry, routes::Connection};

pub async fn run(registry: &Registry, id: &str) -> Result<Connection, ErrorCode> {
    let active = registry.find(id)?;
    active.driver.wait_until_connected().await;
    Ok(active.connection.clone())
}
