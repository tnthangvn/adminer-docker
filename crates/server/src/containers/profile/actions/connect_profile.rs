use ig_core::AppError;
use ig_store::{Secret, SshSignIn};

use crate::containers::{
    connection::{registry::Registry, routes::Connection, tasks::open_session},
    profile::routes::ConnectProfile,
};

pub async fn run(
    registry: &Registry,
    id: String,
    request: ConnectProfile,
) -> Result<Connection, AppError> {
    let profile = registry.with_store(move |store| store.get(&id)).await?;
    let mut target = profile.connection;
    if let Some(password) = given(request.password) {
        target.password = Some(password);
    }
    if let Some(secret) = given(request.ssh_secret)
        && let Some(ssh) = &mut target.ssh
    {
        match &mut ssh.sign_in {
            SshSignIn::Config => {}
            SshSignIn::Key { passphrase, .. } => *passphrase = Some(secret),
            SshSignIn::Password { password } => *password = Some(secret),
        }
    }
    open_session::run(registry, profile.id, Some(profile.name), target).await
}

fn given(secret: Option<String>) -> Option<Secret> {
    secret.filter(|secret| !secret.is_empty()).map(Secret::new)
}
