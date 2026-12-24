use std::sync::Arc;

use axum::{
    Router,
    extract::DefaultBodyLimit,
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
    alter, browse,
    connection::{self, registry::Registry, reopen::reopen_lost_connection},
    profile, query, redis, schema, setting, ssh, transfer,
};

const SECURITY_POLICY: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; \
    img-src 'self' data:; base-uri 'self'; form-action 'self'; frame-ancestors 'none'";
const PASSWORD_BODY_BYTES: usize = 4 * 1024;

pub fn api_routes() -> OpenApiRouter<Registry> {
    OpenApiRouter::new()
        .merge(setting::routes::router())
        .merge(connection::routes::router())
        .merge(profile::routes::router())
        .merge(ssh::routes::router())
        .merge(browse::routes::router())
        .merge(schema::routes::router())
        .merge(alter::routes::router())
        .merge(query::routes::router())
        .merge(transfer::routes::router())
        .merge(redis::routes::router())
}

pub fn open_routes() -> OpenApiRouter<Arc<ServerConfig>> {
    setting::session_routes::router()
}

pub fn password_routes() -> OpenApiRouter<Arc<ServerConfig>> {
    setting::password_routes::router()
}

pub fn build_router(config: ServerConfig) -> Router {
    let network = config.network.as_ref();
    let sqlite_folders = network.map(|network| network.sqlite_folders.clone());
    let registry = Registry::new(config.store.clone(), config.ssh.clone(), sqlite_folders);
    let config = Arc::new(config);
    let local_only = (
        map_response(forbid_storing),
        from_fn_with_state(config.clone(), guard::require_local_origin),
    );
    let api_access = (
        local_only.clone(),
        from_fn_with_state(config.clone(), guard::require_token),
    );
    let mut open = Router::from(open_routes()).layer(from_fn_with_state(
        config.clone(),
        guard::require_link_access,
    ));
    if config.network.is_some() {
        let password =
            Router::from(password_routes()).layer(DefaultBodyLimit::max(PASSWORD_BODY_BYTES));
        open = open.merge(password);
    }
    let open = open
        .method_not_allowed_fallback(route_not_found)
        .layer(local_only)
        .with_state(config.clone());
    let api = Router::from(api_routes())
        .fallback(route_not_found)
        .method_not_allowed_fallback(route_not_found)
        .layer(from_fn_with_state(registry.clone(), reopen_lost_connection))
        .layer(api_access.clone())
        .with_state(registry)
        .merge(open);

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
