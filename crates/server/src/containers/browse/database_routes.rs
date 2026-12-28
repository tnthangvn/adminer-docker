use axum::{Json, extract::State, http::StatusCode};
use ig_core::{ApprovedDatabase, Database, DatabaseDraft, DatabaseOptions, DatabasePreview};
use utoipa_axum::{router::OpenApiRouter, routes};

use super::{
    actions::{create_database, get_database_options, preview_database},
    row_routes::Refused,
};
use crate::{
    containers::connection::registry::Registry,
    engine::{
        error::ApiError,
        extract::{ApiJson, ApiPath},
    },
};

pub fn router() -> OpenApiRouter<Registry> {
    OpenApiRouter::new()
        .routes(routes!(options))
        .routes(routes!(preview))
        .routes(routes!(create))
}

#[utoipa::path(
    get,
    path = "/connections/{connectionId}/database-options",
    operation_id = "getDatabaseOptions",
    tag = "Browse",
    params(("connectionId" = String, Path)),
    responses((status = 200, description = "OK", body = DatabaseOptions), Refused)
)]
async fn options(
    State(registry): State<Registry>,
    ApiPath(id): ApiPath<String>,
) -> Result<Json<DatabaseOptions>, ApiError> {
    Ok(Json(get_database_options::run(&registry, &id).await?))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/preview",
    operation_id = "previewDatabase",
    tag = "Browse",
    params(("connectionId" = String, Path)),
    request_body = DatabaseDraft,
    responses((status = 200, description = "OK", body = DatabasePreview), Refused)
)]
async fn preview(
    State(registry): State<Registry>,
    ApiPath(id): ApiPath<String>,
    ApiJson(draft): ApiJson<DatabaseDraft>,
) -> Result<Json<DatabasePreview>, ApiError> {
    Ok(Json(preview_database::run(&registry, &id, &draft).await?))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases",
    operation_id = "createDatabase",
    tag = "Browse",
    params(("connectionId" = String, Path)),
    request_body = ApprovedDatabase,
    responses((status = 201, description = "Created", body = Database), Refused)
)]
async fn create(
    State(registry): State<Registry>,
    ApiPath(id): ApiPath<String>,
    ApiJson(approved): ApiJson<ApprovedDatabase>,
) -> Result<(StatusCode, Json<Database>), ApiError> {
    let created = create_database::run(&registry, &id, &approved).await?;
    Ok((StatusCode::CREATED, Json(created)))
}
