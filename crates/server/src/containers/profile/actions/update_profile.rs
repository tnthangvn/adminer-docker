use ig_core::AppError;
use ig_store::{Connection, Secret, SshSignIn};

use crate::containers::{
    connection::registry::Registry,
    profile::{routes::ProfileInput, view::Profile},
};

pub async fn run(
    registry: &Registry,
    id: String,
    request: ProfileInput,
) -> Result<Profile, AppError> {
    let input = request.try_into()?;
    let (before, after) = registry
        .with_store(move |store| Ok((store.get(&id)?, store.update(&id, input)?)))
        .await?;
    if still_applies(&before.connection, &after.connection) {
        registry.rename(&after.id, &after.name);
    } else {
        let _ = registry.remove(&after.id);
    }
    Ok(Profile::new(registry, after))
}

fn still_applies(before: &Connection, after: &Connection) -> bool {
    let mut expected = after.clone();
    ignore_unsaved(&mut expected.password, before.password.as_ref());
    if let (Some(expected), Some(before)) = (&mut expected.ssh, &before.ssh) {
        match &mut expected.sign_in {
            SshSignIn::Config => {}
            SshSignIn::Key { passphrase, .. } => {
                ignore_unsaved(passphrase, before.sign_in.secret());
            }
            SshSignIn::Password { password } => ignore_unsaved(password, before.sign_in.secret()),
        }
    }
    expected == *before
}

fn ignore_unsaved(after: &mut Option<Secret>, before: Option<&Secret>) {
    if after.is_none() || before.is_none() {
        *after = before.cloned();
    }
}
