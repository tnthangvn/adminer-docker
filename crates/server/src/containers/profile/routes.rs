use axum::{Json, extract::State, http::StatusCode};
use ig_core::ErrorCode;
use serde::{Deserialize, Serialize};
use utoipa::{IntoResponses, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};

use super::{
    actions::{
        connect_profile, create_profile, delete_profile, list_profiles, reset_profiles,
        reveal_secret, update_profile,
    },
    view::Profile,
};
use crate::{
    containers::connection::{
        input::{ConnectionInput, required},
        registry::Registry,
        routes::Connection,
    },
    engine::{
        error::{ApiError, ErrorBody},
        extract::{ApiJson, ApiPath},
    },
};

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProfileInput {
    name: String,
    save_passwords: bool,
    connection: ConnectionInput,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConnectProfile {
    #[schema(write_only)]
    pub password: Option<String>,
    #[schema(write_only)]
    pub ssh_secret: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct RevealSecret {
    field: RevealSecretField,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum RevealSecretField {
    Password,
    SshSecret,
}

#[derive(Serialize, ToSchema)]
pub struct Secret {
    pub value: String,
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
    #[response(status = 404, description = "Profile not found")]
    NotFound(ErrorBody),
    #[response(status = 500, description = "Saved profiles cannot be decrypted")]
    Unreadable(ErrorBody),
}

impl TryFrom<ProfileInput> for ig_store::ProfileInput {
    type Error = ErrorCode;

    fn try_from(input: ProfileInput) -> Result<Self, ErrorCode> {
        Ok(Self {
            name: required(&input.name)?,
            save_passwords: input.save_passwords,
            connection: input.connection.try_into()?,
        })
    }
}

pub fn router() -> OpenApiRouter<Registry> {
    OpenApiRouter::new()
        .routes(routes!(list, create))
        .routes(routes!(update, delete))
        .routes(routes!(reveal))
        .routes(routes!(connect))
        .routes(routes!(reset))
}

#[utoipa::path(
    get,
    path = "/profiles",
    operation_id = "listProfiles",
    tag = "Profile",
    responses(
        (status = 200, description = "OK", body = Vec<Profile>),
        (status = 401, description = "Access token missing or wrong", body = ErrorBody),
        (status = 403, description = "Host or origin not allowed", body = ErrorBody),
        (status = 500, description = "Saved profiles cannot be decrypted", body = ErrorBody),
    )
)]
async fn list(State(registry): State<Registry>) -> Result<Json<Vec<Profile>>, ApiError> {
    Ok(Json(list_profiles::run(&registry).await?))
}

#[utoipa::path(
    post,
    path = "/profiles",
    operation_id = "createProfile",
    tag = "Profile",
    request_body = ProfileInput,
    responses(
        (status = 201, description = "Saved", body = Profile),
        (status = 400, description = "Request is invalid", body = ErrorBody),
        (status = 401, description = "Access token missing or wrong", body = ErrorBody),
        (status = 403, description = "Host or origin not allowed", body = ErrorBody),
        (status = 500, description = "Saved profiles cannot be decrypted", body = ErrorBody),
    )
)]
async fn create(
    State(registry): State<Registry>,
    ApiJson(request): ApiJson<ProfileInput>,
) -> Result<(StatusCode, Json<Profile>), ApiError> {
    let profile = create_profile::run(&registry, request).await?;
    Ok((StatusCode::CREATED, Json(profile)))
}

#[utoipa::path(
    put,
    path = "/profiles/{profileId}",
    operation_id = "updateProfile",
    tag = "Profile",
    params(("profileId" = String, Path)),
    request_body = ProfileInput,
    responses((status = 200, description = "Saved", body = Profile), Refused)
)]
async fn update(
    State(registry): State<Registry>,
    ApiPath(id): ApiPath<String>,
    ApiJson(request): ApiJson<ProfileInput>,
) -> Result<Json<Profile>, ApiError> {
    Ok(Json(update_profile::run(&registry, id, request).await?))
}

#[utoipa::path(
    delete,
    path = "/profiles/{profileId}",
    operation_id = "deleteProfile",
    tag = "Profile",
    params(("profileId" = String, Path)),
    responses((status = 204, description = "Deleted"), Refused)
)]
async fn delete(
    State(registry): State<Registry>,
    ApiPath(id): ApiPath<String>,
) -> Result<StatusCode, ApiError> {
    delete_profile::run(&registry, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/profiles/{profileId}/reveal",
    operation_id = "revealProfileSecret",
    tag = "Profile",
    params(("profileId" = String, Path)),
    request_body = RevealSecret,
    responses(
        (status = 200, description = "The saved value, empty when nothing is saved", body = Secret),
        Refused
    )
)]
async fn reveal(
    State(registry): State<Registry>,
    ApiPath(id): ApiPath<String>,
    ApiJson(request): ApiJson<RevealSecret>,
) -> Result<Json<Secret>, ApiError> {
    Ok(Json(
        reveal_secret::run(&registry, id, request.field).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/profiles/{profileId}/connect",
    operation_id = "connectProfile",
    tag = "Profile",
    params(("profileId" = String, Path)),
    request_body = ConnectProfile,
    responses(
        (status = 201, description = "Connected", body = Connection),
        Refused,
        (status = 409, description = "SSH host key unknown or changed", body = ErrorBody),
        (status = 422, description = "Refused by the database or the SSH host", body = ErrorBody),
        (status = 502, description = "Server or SSH host unreachable", body = ErrorBody),
        (status = 504, description = "Server did not answer in time", body = ErrorBody),
    )
)]
async fn connect(
    State(registry): State<Registry>,
    ApiPath(id): ApiPath<String>,
    ApiJson(request): ApiJson<ConnectProfile>,
) -> Result<(StatusCode, Json<Connection>), ApiError> {
    let connection = connect_profile::run(&registry, id, request).await?;
    Ok((StatusCode::CREATED, Json(connection)))
}

#[utoipa::path(
    post,
    path = "/profiles/reset",
    operation_id = "resetProfiles",
    tag = "Profile",
    responses(
        (status = 204, description = "The unreadable files were set aside"),
        (status = 401, description = "Access token missing or wrong", body = ErrorBody),
        (status = 403, description = "Host or origin not allowed", body = ErrorBody),
        (status = 409, description = "Saved profiles can be read", body = ErrorBody),
    )
)]
async fn reset(State(registry): State<Registry>) -> Result<StatusCode, ApiError> {
    reset_profiles::run(&registry).await?;
    Ok(StatusCode::NO_CONTENT)
}
