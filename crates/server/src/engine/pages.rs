use std::sync::Arc;

use axum::{
    extract::State,
    http::{
        StatusCode, Uri,
        header::{CACHE_CONTROL, CONTENT_TYPE},
    },
    response::{IntoResponse, Response},
};

use super::config::ServerConfig;

const INDEX: &str = "index.html";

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
