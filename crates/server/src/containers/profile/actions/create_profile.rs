use ig_core::AppError;

use crate::containers::{
    connection::registry::Registry,
    profile::{routes::ProfileInput, view::Profile},
};

pub async fn run(registry: &Registry, request: ProfileInput) -> Result<Profile, AppError> {
    let input = request.try_into()?;
    let profile = registry
        .with_store(move |store| store.create(input))
        .await?;
    Ok(Profile::new(registry, profile))
}
