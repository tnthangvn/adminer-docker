use ig_core::ErrorCode;

use crate::containers::connection::registry::Registry;

pub fn run(registry: &Registry, id: &str) -> Result<(), ErrorCode> {
    registry.remove(id)
}
