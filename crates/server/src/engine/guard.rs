use std::{net::SocketAddr, sync::Arc};

use axum::{
    extract::{ConnectInfo, Request, State},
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
    let host = host_of(request.headers());
    if let Some(origin) = request.headers().get(ORIGIN)
        && !origin
            .to_str()
            .is_ok_and(|origin| config.accepts_origin(origin, host))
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
    let is_signed_in = bearer_token(request.headers()).is_some_and(|token| {
        let has_session = config
            .network
            .as_ref()
            .is_some_and(|network| network.has_session(token));
        has_session || (is_link_accepted(&config, &request) && config.accepts_token(token))
    });
    if !is_signed_in {
        return Err(sign_in_needed(&config));
    }
    Ok(next.run(request).await)
}

pub async fn require_link_access(
    State(config): State<Arc<ServerConfig>>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if !is_link_accepted(&config, &request) {
        return Err(sign_in_needed(&config));
    }
    Ok(next.run(request).await)
}

pub fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
}

fn is_link_accepted(config: &ServerConfig, request: &Request) -> bool {
    let peer = request.extensions().get::<ConnectInfo<SocketAddr>>();
    config.accepts_link(peer.map(|peer| peer.0.ip()), host_of(request.headers()))
}

fn host_of(headers: &HeaderMap) -> &str {
    headers
        .get(HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

fn sign_in_needed(config: &ServerConfig) -> ApiError {
    match config.network {
        Some(_) => ErrorCode::AccessPasswordRequired.into(),
        None => ErrorCode::TokenRequired.into(),
    }
}
