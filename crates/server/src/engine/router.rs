use std::sync::Arc;

use axum::{
    Router,
    http::{
        HeaderValue,
        header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS},
    },
    middleware::{from_fn_with_state, map_response},
    response::Response,
    routing::{any, get},
};
use ig_core::ErrorCode;
use utoipa_axum::router::OpenApiRouter;

use super::{config::ServerConfig, error::ApiError, guard, pages};
use crate::containers::{
    browse,
    connection::{self, registry::Registry},
    setting,
};

const SECURITY_POLICY: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; \
    img-src 'self' data:; base-uri 'self'; form-action 'self'; frame-ancestors 'none'";

pub fn api_routes() -> OpenApiRouter<Registry> {
    OpenApiRouter::new()
        .merge(setting::routes::router())
        .merge(connection::routes::router())
        .merge(browse::routes::router())
}

pub fn build_router(config: ServerConfig) -> Router {
    let config = Arc::new(config);
    let api_access = (
        map_response(forbid_storing),
        from_fn_with_state(config.clone(), guard::require_access),
    );
    let api = Router::from(api_routes())
        .fallback(route_not_found)
        .method_not_allowed_fallback(route_not_found)
        .layer(api_access.clone())
        .with_state(Registry::default());

    Router::new()
        .fallback(get(pages::page_or_asset))
        .with_state(config.clone())
        .nest("/api", api)
        .route("/api/", any(route_not_found).layer(api_access))
        .layer(from_fn_with_state(config, guard::require_local_host))
        .layer(map_response(add_security_headers))
}

async fn route_not_found() -> ApiError {
    ErrorCode::RouteNotFound.into()
}

async fn forbid_storing(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn add_security_headers(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(
        CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(SECURITY_POLICY),
    );
    response
}
