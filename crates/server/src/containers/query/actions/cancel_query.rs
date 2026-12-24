use ig_core::AppError;

use crate::containers::connection::registry::Registry;

pub fn run(registry: &Registry, id: &str, query_id: &str) -> Result<(), AppError> {
    registry.sql(id)?.cancel_query(query_id);
    Ok(())
}
