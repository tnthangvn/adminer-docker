use ig_core::ErrorCode;

use crate::containers::connection::{registry::Registry, routes::Connection};

pub fn run(registry: &Registry, id: &str) -> Result<Connection, ErrorCode> {
    Ok(registry.find(id)?.connection.clone())
}
