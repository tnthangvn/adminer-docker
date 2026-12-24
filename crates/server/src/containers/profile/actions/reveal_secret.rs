use ig_core::AppError;

use crate::containers::{
    connection::registry::Registry,
    profile::routes::{RevealSecretField, Secret},
};

pub async fn run(
    registry: &Registry,
    id: String,
    field: RevealSecretField,
) -> Result<Secret, AppError> {
    let profile = registry.with_store(move |store| store.get(&id)).await?;
    let secret = match field {
        RevealSecretField::Password => profile.connection.password.as_ref(),
        RevealSecretField::SshSecret => profile.ssh_secret(),
    };
    Ok(Secret {
        value: secret.map_or_else(String::new, |secret| secret.expose().to_owned()),
    })
}
