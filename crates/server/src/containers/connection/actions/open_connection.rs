use ig_core::{AppError, ErrorCode};
use ig_store::{Connection, SshSignIn};

use crate::containers::connection::{
    input::ConnectionInput, registry::Registry, routes, tasks::open_session,
};

pub async fn run(
    registry: &Registry,
    request: ConnectionInput,
) -> Result<routes::Connection, AppError> {
    let target: Connection = request.try_into()?;
    if let Some(ssh) = &target.ssh
        && matches!(ssh.sign_in, SshSignIn::Password { password: None })
    {
        return Err(ErrorCode::SshLoginFailed.into());
    }
    open_session::run(registry, random_id()?, None, target).await
}

fn random_id() -> Result<String, AppError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| ErrorCode::Unexpected)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
