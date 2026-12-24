use ig_core::AppError;
use ig_store::Store;

use crate::containers::connection::registry::Registry;

pub async fn run(registry: &Registry) -> Result<(), AppError> {
    registry.with_store(Store::reset).await
}
