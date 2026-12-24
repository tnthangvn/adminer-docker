use ig_core::AppError;
use ig_store::Store;

use crate::containers::{connection::registry::Registry, profile::view::Profile};

pub async fn run(registry: &Registry) -> Result<Vec<Profile>, AppError> {
    let profiles = registry.with_store(Store::list).await?;
    Ok(profiles
        .into_iter()
        .map(|profile| Profile::new(registry, profile))
        .collect())
}
