use std::sync::Arc;

use axum::{
    extract::{Query, State, rejection::QueryRejection},
    http::{
        StatusCode, Uri,
        header::{CACHE_CONTROL, CONTENT_TYPE, SET_COOKIE},
    },
    response::{IntoResponse, Redirect, Response},
};
use serde::Deserialize;

use super::config::ServerConfig;

const INDEX: &str = "index.html";

#[derive(Deserialize)]
pub struct AccessQuery {
    token: Option<String>,
}

pub async fn home(
    State(config): State<Arc<ServerConfig>>,
    query: Result<Query<AccessQuery>, QueryRejection>,
) -> Response {
    let token = query.ok().and_then(|Query(access)| access.token);
    if !token.is_some_and(|token| config.accepts_token(&token)) {
        return serve(&config, INDEX);
    }
    let cookie = format!(
        "{}={}; HttpOnly; SameSite=Strict; Path=/",
        config.session_cookie_name(),
        config.token
    );
    let headers = [(SET_COOKIE, cookie), (CACHE_CONTROL, "no-store".to_owned())];
    (headers, Redirect::to("/")).into_response()
}

pub async fn page_or_asset(State(config): State<Arc<ServerConfig>>, uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let file_name = path.rsplit('/').next().unwrap_or_default();
    if file_name.contains('.') {
        serve(&config, path)
    } else {
        serve(&config, INDEX)
    }
}

fn serve(config: &ServerConfig, path: &str) -> Response {
    let Some(content) = (config.assets)(path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let content_type = mime_guess::from_path(path).first_or_octet_stream();
    let cache_control = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let headers = [
        (CONTENT_TYPE, content_type.as_ref()),
        (CACHE_CONTROL, cache_control),
    ];
    (headers, content).into_response()
}
