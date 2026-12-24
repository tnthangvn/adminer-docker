use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
};
use ig_core::{
    ActionResults, Affected, CellInput, CellPath, Filter, InsertedRow, RowCells, RowCount, RowKey,
    RowPage, RowSearch, RowUpdate, TableAction, TableColumns, TablePath, TextMatches,
};
use serde::Deserialize;
use utoipa::{IntoParams, IntoResponses, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};

use super::actions::{
    count_rows, delete_rows, describe_columns, find_text, get_row, insert_row, run_table_action,
    search_rows, update_rows,
};
use crate::{
    containers::connection::registry::Registry,
    engine::{
        error::{ApiError, ErrorBody},
        extract::{ApiJson, ApiPath, ApiQuery},
    },
};

const MAX_BODY_BYTES: usize = 64 * 1024 * 1024;

#[derive(Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Path)]
pub struct SchemaParams {
    pub connection_id: String,
    pub database: String,
    pub schema: String,
}

#[derive(Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Path)]
pub struct TableParams {
    pub connection_id: String,
    pub database: String,
    pub schema: String,
    pub table: String,
}

impl TableParams {
    pub fn path(&self) -> TablePath<'_> {
        TablePath {
            database: &self.database,
            schema: &self.schema,
            table: &self.table,
        }
    }

    pub fn cell<'a>(&'a self, key: &'a RowKey, column: &'a str) -> CellPath<'a> {
        CellPath {
            table: self.path(),
            key,
            column,
        }
    }
}

#[derive(Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct TextSearch {
    pub text: String,
    #[param(minimum = 1)]
    pub limit_per_table: u32,
}

#[derive(Deserialize, ToSchema)]
pub struct RowFilters {
    filters: Vec<Filter>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RowSelection {
    key: RowKey,
    #[serde(default)]
    binary_limit: Option<u32>,
}

#[derive(Deserialize, ToSchema)]
pub struct RowDeletion {
    keys: Vec<RowKey>,
}

#[derive(Deserialize, ToSchema)]
pub struct NewRow {
    values: BTreeMap<String, CellInput>,
}

#[derive(IntoResponses)]
#[expect(dead_code)]
pub enum Refused {
    #[response(status = 400, description = "Request is invalid")]
    Invalid(ErrorBody),
    #[response(status = 401, description = "Access token missing or wrong")]
    TokenRequired(ErrorBody),
    #[response(status = 403, description = "Host or origin not allowed")]
    Forbidden(ErrorBody),
    #[response(status = 404, description = "Connection, table or row not found")]
    NotFound(ErrorBody),
    #[response(
        status = 422,
        description = "Refused by the database, or the table has no key"
    )]
    Rejected(ErrorBody),
    #[response(status = 502, description = "Server unreachable or connection lost")]
    Unreachable(ErrorBody),
    #[response(status = 504, description = "Server did not answer in time")]
    TimedOut(ErrorBody),
}

pub fn router() -> OpenApiRouter<Registry> {
    OpenApiRouter::new()
        .routes(routes!(columns))
        .routes(routes!(search))
        .routes(routes!(count))
        .routes(routes!(get))
        .routes(routes!(insert, update))
        .routes(routes!(delete))
        .routes(routes!(run_action))
        .routes(routes!(search_text))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

#[utoipa::path(
    get,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}/tables/{table}/columns",
    operation_id = "listColumns",
    tag = "Browse",
    params(TableParams),
    responses((status = 200, description = "OK", body = TableColumns), Refused)
)]
async fn columns(
    State(registry): State<Registry>,
    ApiPath(table): ApiPath<TableParams>,
) -> Result<Json<TableColumns>, ApiError> {
    Ok(Json(describe_columns::run(&registry, &table).await?))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}/tables/{table}/rows/search",
    operation_id = "searchRows",
    tag = "Browse",
    params(TableParams),
    request_body = RowSearch,
    responses((status = 200, description = "OK", body = RowPage), Refused)
)]
async fn search(
    State(registry): State<Registry>,
    ApiPath(table): ApiPath<TableParams>,
    ApiJson(request): ApiJson<RowSearch>,
) -> Result<Json<RowPage>, ApiError> {
    Ok(Json(search_rows::run(&registry, &table, &request).await?))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}/tables/{table}/rows/count",
    operation_id = "countRows",
    tag = "Browse",
    params(TableParams),
    request_body = RowFilters,
    responses((status = 200, description = "OK", body = RowCount), Refused)
)]
async fn count(
    State(registry): State<Registry>,
    ApiPath(table): ApiPath<TableParams>,
    ApiJson(request): ApiJson<RowFilters>,
) -> Result<Json<RowCount>, ApiError> {
    let count = count_rows::run(&registry, &table, &request.filters).await?;
    Ok(Json(count))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}/tables/{table}/rows/get",
    operation_id = "getRow",
    tag = "Browse",
    params(TableParams),
    request_body = RowSelection,
    responses((status = 200, description = "OK", body = RowCells), Refused)
)]
async fn get(
    State(registry): State<Registry>,
    ApiPath(table): ApiPath<TableParams>,
    ApiJson(request): ApiJson<RowSelection>,
) -> Result<Json<RowCells>, ApiError> {
    let RowSelection { key, binary_limit } = &request;
    let row = get_row::run(&registry, &table, key, *binary_limit).await?;
    Ok(Json(row))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}/tables/{table}/rows",
    operation_id = "insertRow",
    tag = "Browse",
    params(TableParams),
    request_body = NewRow,
    responses((status = 201, description = "Inserted", body = InsertedRow), Refused)
)]
async fn insert(
    State(registry): State<Registry>,
    ApiPath(table): ApiPath<TableParams>,
    ApiJson(request): ApiJson<NewRow>,
) -> Result<(StatusCode, Json<InsertedRow>), ApiError> {
    let inserted = insert_row::run(&registry, &table, &request.values).await?;
    Ok((StatusCode::CREATED, Json(inserted)))
}

#[utoipa::path(
    patch,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}/tables/{table}/rows",
    operation_id = "updateRows",
    tag = "Browse",
    params(TableParams),
    request_body = RowUpdate,
    responses(
        (status = 200, description = "Updated", body = Affected),
        (status = 409, description = "Row changed since it was read", body = ErrorBody),
        Refused,
    )
)]
async fn update(
    State(registry): State<Registry>,
    ApiPath(table): ApiPath<TableParams>,
    ApiJson(request): ApiJson<RowUpdate>,
) -> Result<Json<Affected>, ApiError> {
    Ok(Json(update_rows::run(&registry, &table, &request).await?))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}/tables/{table}/rows/delete",
    operation_id = "deleteRows",
    tag = "Browse",
    params(TableParams),
    request_body = RowDeletion,
    responses((status = 200, description = "Deleted", body = Affected), Refused)
)]
async fn delete(
    State(registry): State<Registry>,
    ApiPath(table): ApiPath<TableParams>,
    ApiJson(request): ApiJson<RowDeletion>,
) -> Result<Json<Affected>, ApiError> {
    let affected = delete_rows::run(&registry, &table, &request.keys).await?;
    Ok(Json(affected))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}/tables/actions",
    operation_id = "runTableAction",
    tag = "Browse",
    params(SchemaParams),
    request_body = TableAction,
    responses((status = 200, description = "OK", body = ActionResults), Refused)
)]
async fn run_action(
    State(registry): State<Registry>,
    ApiPath(schema): ApiPath<SchemaParams>,
    ApiJson(request): ApiJson<TableAction>,
) -> Result<Json<ActionResults>, ApiError> {
    let results = run_table_action::run(&registry, &schema, &request).await?;
    Ok(Json(results))
}

#[utoipa::path(
    get,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}/search",
    operation_id = "searchText",
    tag = "Browse",
    params(SchemaParams, TextSearch),
    responses((status = 200, description = "OK", body = TextMatches), Refused)
)]
async fn search_text(
    State(registry): State<Registry>,
    ApiPath(schema): ApiPath<SchemaParams>,
    ApiQuery(request): ApiQuery<TextSearch>,
) -> Result<Json<TextMatches>, ApiError> {
    Ok(Json(find_text::run(&registry, &schema, &request).await?))
}
