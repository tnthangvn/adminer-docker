use axum::{Json, extract::State, http::StatusCode};
use ig_core::{Capabilities, System};
use serde::Serialize;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use super::{
    actions::{close_connection, get_connection, open_connection},
    input::ConnectionInput,
    registry::Registry,
};
use crate::engine::{
    error::{ApiError, ErrorBody},
    extract::{ApiJson, ApiPath},
};

#[derive(Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    pub id: String,
    pub profile_id: Option<String>,
    pub name: Option<String>,
    pub system: System,
    pub server: String,
    pub username: String,
    pub database: Option<String>,
    pub via: Option<String>,
    pub capabilities: Capabilities,
}

pub fn router() -> OpenApiRouter<Registry> {
    OpenApiRouter::new()
        .routes(routes!(open))
        .routes(routes!(get, close))
}

#[utoipa::path(
    post,
    path = "/connections",
    operation_id = "openConnection",
    tag = "Connection",
    request_body = ConnectionInput,
    responses(
        (status = 201, description = "Connected", body = Connection),
        (status = 400, description = "Request is invalid", body = ErrorBody),
        (status = 401, description = "Access token missing or wrong", body = ErrorBody),
        (status = 403, description = "Host or origin not allowed", body = ErrorBody),
        (status = 409, description = "SSH host key unknown or changed", body = ErrorBody),
        (status = 422, description = "Refused by the database or the SSH host", body = ErrorBody),
        (status = 500, description = "Unexpected error", body = ErrorBody),
        (status = 502, description = "Server unreachable or connection lost", body = ErrorBody),
        (status = 504, description = "Server did not answer in time", body = ErrorBody),
    )
)]
async fn open(
    State(registry): State<Registry>,
    ApiJson(request): ApiJson<ConnectionInput>,
) -> Result<(StatusCode, Json<Connection>), ApiError> {
    let connection = open_connection::run(&registry, request).await?;
    Ok((StatusCode::CREATED, Json(connection)))
}

#[utoipa::path(
    get,
    path = "/connections/{connectionId}",
    operation_id = "getConnection",
    tag = "Connection",
    params(("connectionId" = String, Path)),
    responses(
        (status = 200, description = "OK", body = Connection),
        (status = 400, description = "Request is invalid", body = ErrorBody),
        (status = 401, description = "Access token missing or wrong", body = ErrorBody),
        (status = 403, description = "Host or origin not allowed", body = ErrorBody),
        (status = 404, description = "Connection not found", body = ErrorBody),
        (status = 409, description = "Password needed to reopen the connection", body = ErrorBody),
    )
)]
async fn get(
    State(registry): State<Registry>,
    ApiPath(id): ApiPath<String>,
) -> Result<Json<Connection>, ApiError> {
    Ok(Json(get_connection::run(&registry, &id).await?))
}

#[utoipa::path(
    delete,
    path = "/connections/{connectionId}",
    operation_id = "closeConnection",
    tag = "Connection",
    params(("connectionId" = String, Path)),
    responses(
        (status = 204, description = "Closed"),
        (status = 400, description = "Request is invalid", body = ErrorBody),
        (status = 401, description = "Access token missing or wrong", body = ErrorBody),
        (status = 403, description = "Host or origin not allowed", body = ErrorBody),
        (status = 404, description = "Connection not found", body = ErrorBody),
    )
)]
async fn close(
    State(registry): State<Registry>,
    ApiPath(id): ApiPath<String>,
) -> Result<StatusCode, ApiError> {
    close_connection::run(&registry, &id)?;
    Ok(StatusCode::NO_CONTENT)
}
