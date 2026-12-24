use axum::{Json, extract::State, http::StatusCode};
use ig_core::{
    AppliedTableChange, ApprovedTableChange, ColumnTypes, TableChange, TableChangePreview,
    TableMove,
};
use serde::Deserialize;
use utoipa::{IntoParams, IntoResponses, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};

use super::actions::{
    apply_table_change, create_schema, drop_schema, list_column_types, move_tables,
    preview_table_change,
};
use crate::{
    containers::connection::registry::Registry,
    engine::{
        error::{ApiError, ErrorBody},
        extract::{ApiJson, ApiPath, ApiQuery},
    },
};

#[derive(Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Path)]
pub struct DatabasePath {
    pub connection_id: String,
    pub database: String,
}

#[derive(Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Path)]
pub struct SchemaPath {
    pub connection_id: String,
    pub database: String,
    pub schema: String,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SchemaDeletion {
    #[serde(default)]
    pub cascade: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct NewSchema {
    pub name: String,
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
    #[response(status = 404, description = "Connection or table not found")]
    NotFound(ErrorBody),
    #[response(
        status = 409,
        description = "Table name is taken, table changed since the preview, or a sign-in step is needed"
    )]
    Conflict(ErrorBody),
    #[response(status = 422, description = "Refused by the database")]
    Rejected(ErrorBody),
    #[response(status = 502, description = "Server unreachable or connection lost")]
    Unreachable(ErrorBody),
    #[response(status = 504, description = "Server did not answer in time")]
    TimedOut(ErrorBody),
}

pub fn router() -> OpenApiRouter<Registry> {
    OpenApiRouter::new()
        .routes(routes!(types))
        .routes(routes!(preview))
        .routes(routes!(apply))
        .routes(routes!(move_to_schema))
        .routes(routes!(create))
        .routes(routes!(delete))
}

#[utoipa::path(
    get,
    path = "/connections/{connectionId}/databases/{database}/types",
    operation_id = "listColumnTypes",
    tag = "Alter",
    params(DatabasePath),
    responses((status = 200, description = "OK", body = ColumnTypes), Refused)
)]
async fn types(
    State(registry): State<Registry>,
    ApiPath(path): ApiPath<DatabasePath>,
) -> Result<Json<ColumnTypes>, ApiError> {
    let types = list_column_types::run(&registry, &path.connection_id, &path.database).await?;
    Ok(Json(types))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}/tables/preview",
    operation_id = "previewTableChange",
    tag = "Alter",
    params(SchemaPath),
    request_body = TableChange,
    responses((status = 200, description = "OK", body = TableChangePreview), Refused)
)]
async fn preview(
    State(registry): State<Registry>,
    ApiPath(path): ApiPath<SchemaPath>,
    ApiJson(change): ApiJson<TableChange>,
) -> Result<Json<TableChangePreview>, ApiError> {
    let preview = preview_table_change::run(&registry, &path, &change).await?;
    Ok(Json(preview))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}/tables/apply",
    operation_id = "applyTableChange",
    tag = "Alter",
    params(SchemaPath),
    request_body = ApprovedTableChange,
    responses((status = 200, description = "OK", body = AppliedTableChange), Refused)
)]
async fn apply(
    State(registry): State<Registry>,
    ApiPath(path): ApiPath<SchemaPath>,
    ApiJson(approved): ApiJson<ApprovedTableChange>,
) -> Result<Json<AppliedTableChange>, ApiError> {
    let applied = apply_table_change::run(&registry, &path, &approved).await?;
    Ok(Json(applied))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}/tables/move",
    operation_id = "moveTables",
    tag = "Alter",
    params(SchemaPath),
    request_body = TableMove,
    responses((status = 204, description = "Moved"), Refused)
)]
async fn move_to_schema(
    State(registry): State<Registry>,
    ApiPath(path): ApiPath<SchemaPath>,
    ApiJson(request): ApiJson<TableMove>,
) -> Result<StatusCode, ApiError> {
    move_tables::run(&registry, &path, &request).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/{database}/schemas",
    operation_id = "createSchema",
    tag = "Alter",
    params(DatabasePath),
    request_body = NewSchema,
    responses((status = 204, description = "Created"), Refused)
)]
async fn create(
    State(registry): State<Registry>,
    ApiPath(path): ApiPath<DatabasePath>,
    ApiJson(schema): ApiJson<NewSchema>,
) -> Result<StatusCode, ApiError> {
    create_schema::run(&registry, &path.connection_id, &path.database, &schema.name).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}",
    operation_id = "dropSchema",
    tag = "Alter",
    params(SchemaPath, SchemaDeletion),
    responses((status = 204, description = "Dropped"), Refused)
)]
async fn delete(
    State(registry): State<Registry>,
    ApiPath(path): ApiPath<SchemaPath>,
    ApiQuery(deletion): ApiQuery<SchemaDeletion>,
) -> Result<StatusCode, ApiError> {
    drop_schema::run(&registry, &path, deletion.cascade).await?;
    Ok(StatusCode::NO_CONTENT)
}
