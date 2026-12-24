use axum::{
    extract::{MatchedPath, RawPathParams, Request, State, rejection::RawPathParamsRejection},
    http::Method,
    middleware::Next,
    response::Response,
};
use ig_core::{AppError, ErrorCode};
use ig_store::{Profile, SshSignIn};

use super::{registry::Registry, tasks::open_session};
use crate::engine::error::ApiError;

pub async fn reopen_lost_connection(
    State(registry): State<Registry>,
    path: Option<MatchedPath>,
    params: Result<RawPathParams, RawPathParamsRejection>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let is_closing = request.method() == Method::DELETE
        && path.is_some_and(|path| path.as_str().ends_with("/connections/{connectionId}"));
    let params = params.ok();
    let id = params
        .iter()
        .flatten()
        .find_map(|(name, value)| (name == "connectionId").then_some(value));
    if let Some(id) = id
        && !is_closing
        && !registry.is_open(id)
    {
        registry.share_attempt(id, reopen(&registry, id)).await?;
    }
    Ok(next.run(request).await)
}

async fn reopen(registry: &Registry, id: &str) -> Result<(), AppError> {
    if registry.is_open(id) {
        return Ok(());
    }
    let wanted = id.to_owned();
    let profile = registry
        .with_store(move |store| store.get(&wanted))
        .await
        .map_err(|error| match error.code {
            ErrorCode::ProfileNotFound => ErrorCode::ConnectionNotFound.into(),
            _ => error,
        })?;
    let takes_passphrase = takes_passphrase(&profile);
    open_session::run(registry, profile.id, Some(profile.name), profile.connection)
        .await
        .map(drop)
        .map_err(|error| match error.code {
            ErrorCode::PasswordRequired => ErrorCode::PasswordNeeded.into(),
            ErrorCode::PassphraseRequired | ErrorCode::PassphraseWrong if takes_passphrase => {
                ErrorCode::PasswordNeeded.into()
            }
            _ => error,
        })
}

fn takes_passphrase(profile: &Profile) -> bool {
    let ssh = profile.connection.ssh.as_ref();
    ssh.is_some_and(|ssh| matches!(ssh.sign_in, SshSignIn::Key { .. }))
}
