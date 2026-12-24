use axum::{
    Json,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
};
use ig_core::{
    Affected, CommandReply, KeyContent, KeyExpiry, KeyPage, KeyPatch, KeyRead, KeyRename,
    KeySearch, KeyWrite, RedisOverview, RedisText,
};
use serde::Deserialize;
use utoipa::{IntoParams, IntoResponses, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};

use super::actions::{
    delete_keys, expire_key, get_key, get_overview, patch_key, rename_key, run_command,
    search_keys, set_key,
};
use crate::{
    containers::connection::registry::Registry,
    engine::{
        error::{ApiError, ErrorBody},
        extract::{ApiJson, ApiPath},
    },
};

const MAX_BODY_BYTES: usize = 64 * 1024 * 1024;

#[derive(Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Path)]
pub struct DatabaseParams {
    pub connection_id: String,
    pub database: u32,
}

#[derive(Deserialize, ToSchema)]
pub struct KeyDeletion {
    keys: Vec<RedisText>,
}

#[derive(Deserialize, ToSchema)]
pub struct RedisCommand {
    command: String,
}

#[derive(IntoResponses)]
#[expect(dead_code)]
enum Refused {
    #[response(status = 400, description = "Request is invalid")]
    Invalid(ErrorBody),
    #[response(status = 401, description = "Access token missing or wrong")]
    TokenRequired(ErrorBody),
    #[response(status = 403, description = "Host or origin not allowed")]
    Forbidden(ErrorBody),
    #[response(status = 404, description = "Connection or key not found")]
    NotFound(ErrorBody),
    #[response(
        status = 409,
        description = "Key exists or changed, or the connection needs its password"
    )]
    Conflict(ErrorBody),
    #[response(
        status = 422,
        description = "Refused by the server, wrong key type, or not a Redis connection"
    )]
    Rejected(ErrorBody),
    #[response(status = 502, description = "Server unreachable or connection lost")]
    Unreachable(ErrorBody),
    #[response(status = 504, description = "Server did not answer in time")]
    TimedOut(ErrorBody),
}

pub fn router() -> OpenApiRouter<Registry> {
    OpenApiRouter::new()
        .routes(routes!(overview))
        .routes(routes!(search))
        .routes(routes!(get))
        .routes(routes!(set))
        .routes(routes!(patch))
        .routes(routes!(rename))
        .routes(routes!(expire))
        .routes(routes!(delete))
        .routes(routes!(command))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

#[utoipa::path(
    get,
    path = "/connections/{connectionId}/redis",
    operation_id = "getRedisOverview",
    tag = "Redis",
    params(("connectionId" = String, Path)),
    responses((status = 200, description = "OK", body = RedisOverview), Refused)
)]
async fn overview(
    State(registry): State<Registry>,
    ApiPath(id): ApiPath<String>,
) -> Result<Json<RedisOverview>, ApiError> {
    Ok(Json(get_overview::run(&registry, &id).await?))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/redis/{database}/keys/search",
    operation_id = "searchRedisKeys",
    tag = "Redis",
    params(DatabaseParams),
    request_body = KeySearch,
    responses((status = 200, description = "OK", body = KeyPage), Refused)
)]
async fn search(
    State(registry): State<Registry>,
    ApiPath(database): ApiPath<DatabaseParams>,
    ApiJson(request): ApiJson<KeySearch>,
) -> Result<Json<KeyPage>, ApiError> {
    let answer = search_keys::run(&registry, &database, &request).await?;
    Ok(Json(answer))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/redis/{database}/keys/get",
    operation_id = "getRedisKey",
    tag = "Redis",
    params(DatabaseParams),
    request_body = KeyRead,
    responses((status = 200, description = "OK", body = KeyContent), Refused)
)]
async fn get(
    State(registry): State<Registry>,
    ApiPath(database): ApiPath<DatabaseParams>,
    ApiJson(request): ApiJson<KeyRead>,
) -> Result<Json<KeyContent>, ApiError> {
    let answer = get_key::run(&registry, &database, &request).await?;
    Ok(Json(answer))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/redis/{database}/keys/set",
    operation_id = "setRedisKey",
    tag = "Redis",
    params(DatabaseParams),
    request_body = KeyWrite,
    responses((status = 204, description = "Saved"), Refused)
)]
async fn set(
    State(registry): State<Registry>,
    ApiPath(database): ApiPath<DatabaseParams>,
    ApiJson(request): ApiJson<KeyWrite>,
) -> Result<StatusCode, ApiError> {
    set_key::run(&registry, &database, &request).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    patch,
    path = "/connections/{connectionId}/redis/{database}/keys/entries",
    operation_id = "updateRedisEntries",
    tag = "Redis",
    params(DatabaseParams),
    request_body = KeyPatch,
    responses((status = 200, description = "OK", body = Affected), Refused)
)]
async fn patch(
    State(registry): State<Registry>,
    ApiPath(database): ApiPath<DatabaseParams>,
    ApiJson(request): ApiJson<KeyPatch>,
) -> Result<Json<Affected>, ApiError> {
    let answer = patch_key::run(&registry, &database, &request).await?;
    Ok(Json(answer))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/redis/{database}/keys/rename",
    operation_id = "renameRedisKey",
    tag = "Redis",
    params(DatabaseParams),
    request_body = KeyRename,
    responses((status = 204, description = "Renamed"), Refused)
)]
async fn rename(
    State(registry): State<Registry>,
    ApiPath(database): ApiPath<DatabaseParams>,
    ApiJson(request): ApiJson<KeyRename>,
) -> Result<StatusCode, ApiError> {
    rename_key::run(&registry, &database, &request).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/redis/{database}/keys/expire",
    operation_id = "expireRedisKey",
    tag = "Redis",
    params(DatabaseParams),
    request_body = KeyExpiry,
    responses((status = 204, description = "Saved"), Refused)
)]
async fn expire(
    State(registry): State<Registry>,
    ApiPath(database): ApiPath<DatabaseParams>,
    ApiJson(request): ApiJson<KeyExpiry>,
) -> Result<StatusCode, ApiError> {
    expire_key::run(&registry, &database, &request).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/redis/{database}/keys/delete",
    operation_id = "deleteRedisKeys",
    tag = "Redis",
    params(DatabaseParams),
    request_body = KeyDeletion,
    responses((status = 200, description = "OK", body = Affected), Refused)
)]
async fn delete(
    State(registry): State<Registry>,
    ApiPath(database): ApiPath<DatabaseParams>,
    ApiJson(request): ApiJson<KeyDeletion>,
) -> Result<Json<Affected>, ApiError> {
    let answer = delete_keys::run(&registry, &database, &request.keys).await?;
    Ok(Json(answer))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/redis/{database}/command",
    operation_id = "runRedisCommand",
    tag = "Redis",
    params(DatabaseParams),
    request_body = RedisCommand,
    responses((status = 200, description = "OK", body = CommandReply), Refused)
)]
async fn command(
    State(registry): State<Registry>,
    ApiPath(database): ApiPath<DatabaseParams>,
    ApiJson(request): ApiJson<RedisCommand>,
) -> Result<Json<CommandReply>, ApiError> {
    let answer = run_command::run(&registry, &database, &request.command).await?;
    Ok(Json(answer))
}
