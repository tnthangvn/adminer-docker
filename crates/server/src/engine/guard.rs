use std::sync::Arc;

use axum::{
    extract::{Request, State},
    http::{
        HeaderMap,
        header::{AUTHORIZATION, COOKIE, HOST, ORIGIN},
    },
    middleware::Next,
    response::Response,
};
use ig_core::ErrorCode;

use super::{config::ServerConfig, error::ApiError};

pub async fn require_local_host(
    State(config): State<Arc<ServerConfig>>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let host = request.headers().get(HOST).and_then(|v| v.to_str().ok());
    if !host.is_some_and(|host| config.accepts_host(host)) {
        return Err(ErrorCode::ForbiddenOrigin.into());
    }
    Ok(next.run(request).await)
}

pub async fn require_access(
    State(config): State<Arc<ServerConfig>>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let headers = request.headers();
    if let Some(origin) = headers.get(ORIGIN)
        && !origin.to_str().is_ok_and(|o| config.accepts_origin(o))
    {
        return Err(ErrorCode::ForbiddenOrigin.into());
    }
    if !has_valid_token(&config, headers) {
        return Err(ErrorCode::TokenRequired.into());
    }
    Ok(next.run(request).await)
}

fn has_valid_token(config: &ServerConfig, headers: &HeaderMap) -> bool {
    let bearer = headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let cookie_name = config.session_cookie_name();
    let cookies = headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .filter(|(name, _)| *name == cookie_name)
        .map(|(_, value)| value);
    bearer
        .into_iter()
        .chain(cookies)
        .any(|token| config.accepts_token(token))
}
