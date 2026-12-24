use std::sync::Arc;

use axum::{
    extract::{Request, State},
    http::{
        HeaderMap,
        header::{AUTHORIZATION, HOST, ORIGIN},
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

pub async fn require_local_origin(
    State(config): State<Arc<ServerConfig>>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if let Some(origin) = request.headers().get(ORIGIN)
        && !origin.to_str().is_ok_and(|o| config.accepts_origin(o))
    {
        return Err(ErrorCode::ForbiddenOrigin.into());
    }
    Ok(next.run(request).await)
}

pub async fn require_token(
    State(config): State<Arc<ServerConfig>>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if !has_valid_token(&config, request.headers()) {
        return Err(ErrorCode::TokenRequired.into());
    }
    Ok(next.run(request).await)
}

fn has_valid_token(config: &ServerConfig, headers: &HeaderMap) -> bool {
    headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .is_some_and(|token| config.accepts_token(token))
}
