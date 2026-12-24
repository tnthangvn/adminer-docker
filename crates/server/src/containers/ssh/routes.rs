use axum::{Json, extract::State, http::StatusCode};
use ig_tunnel::SshHost;
use serde::Deserialize;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use super::actions::{list_ssh_hosts, trust_ssh_host};
use crate::{
    containers::connection::registry::Registry,
    engine::{
        error::{ApiError, ErrorBody},
        extract::ApiJson,
    },
};

#[derive(Deserialize, ToSchema)]
pub struct TrustHost {
    pub host: String,
    pub port: u16,
    pub fingerprint: String,
}

pub fn router() -> OpenApiRouter<Registry> {
    OpenApiRouter::new()
        .routes(routes!(hosts))
        .routes(routes!(trust))
}

#[utoipa::path(
    get,
    path = "/ssh/hosts",
    operation_id = "listSshHosts",
    tag = "Ssh",
    responses(
        (status = 200, description = "OK", body = Vec<SshHost>),
        (status = 401, description = "Access token missing or wrong", body = ErrorBody),
        (status = 403, description = "Host or origin not allowed", body = ErrorBody),
    )
)]
async fn hosts(State(registry): State<Registry>) -> Result<Json<Vec<SshHost>>, ApiError> {
    Ok(Json(list_ssh_hosts::run(&registry).await?))
}

#[utoipa::path(
    post,
    path = "/ssh/known-hosts",
    operation_id = "trustSshHost",
    tag = "Ssh",
    request_body = TrustHost,
    responses(
        (status = 204, description = "Trusted"),
        (status = 400, description = "Request is invalid", body = ErrorBody),
        (status = 401, description = "Access token missing or wrong", body = ErrorBody),
        (status = 403, description = "Host or origin not allowed", body = ErrorBody),
        (status = 409, description = "Host key not offered in this run, or changed", body = ErrorBody),
        (status = 500, description = "known_hosts cannot be read or written", body = ErrorBody),
    )
)]
async fn trust(
    State(registry): State<Registry>,
    ApiJson(key): ApiJson<TrustHost>,
) -> Result<StatusCode, ApiError> {
    trust_ssh_host::run(&registry, key).await?;
    Ok(StatusCode::NO_CONTENT)
}
