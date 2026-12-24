use ig_core::AppError;

use crate::containers::connection::registry::Registry;

pub async fn run(registry: &Registry, id: String) -> Result<(), AppError> {
    let deleted = id.clone();
    registry
        .with_store(move |store| store.delete(&deleted))
        .await?;
    let _ = registry.remove(&id);
    Ok(())
}
