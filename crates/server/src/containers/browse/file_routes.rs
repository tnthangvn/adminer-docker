use axum::{
    Json,
    body::Bytes,
    extract::{DefaultBodyLimit, State, rejection::BytesRejection},
    response::IntoResponse,
};
use ig_core::{Affected, ErrorCode, FileVersion, RowKey};
use serde::Deserialize;
use utoipa::IntoParams;
use utoipa_axum::{router::OpenApiRouter, routes};

use super::{
    actions::{get_file_version, read_file, write_file},
    row_routes::{Refused, TableParams},
};
use crate::{
    containers::{connection::registry::Registry, transfer::routes::attached},
    engine::{
        error::{ApiError, ErrorBody},
        extract::{ApiPath, ApiQuery},
    },
};

const MAX_FILE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CellParams {
    column: String,
    key: String,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct FileParams {
    column: String,
    key: String,
    version: String,
}

pub fn router() -> OpenApiRouter<Registry> {
    OpenApiRouter::new()
        .routes(routes!(read, write))
        .routes(routes!(version))
        .layer(DefaultBodyLimit::max(MAX_FILE_BYTES))
}

fn read_key(text: &str) -> Result<RowKey, ApiError> {
    let Json(key) = Json::from_bytes(text.as_bytes())?;
    Ok(key)
}

#[utoipa::path(
    get,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}/tables/{table}/rows/file",
    operation_id = "readFile",
    tag = "Browse",
    params(TableParams, CellParams),
    responses(
        (
            status = 200,
            description = "The content of a binary cell",
            content_type = "application/octet-stream",
            body = Vec<u8>,
        ),
        Refused,
    )
)]
async fn read(
    State(registry): State<Registry>,
    ApiPath(table): ApiPath<TableParams>,
    ApiQuery(cell): ApiQuery<CellParams>,
) -> Result<impl IntoResponse, ApiError> {
    let key = read_key(&cell.key)?;
    let file = read_file::run(&registry, table, key, cell.column).await?;
    Ok(attached(file))
}

#[utoipa::path(
    get,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}/tables/{table}/rows/file/version",
    operation_id = "getFileVersion",
    tag = "Browse",
    params(TableParams, CellParams),
    responses((status = 200, description = "OK", body = FileVersion), Refused)
)]
async fn version(
    State(registry): State<Registry>,
    ApiPath(table): ApiPath<TableParams>,
    ApiQuery(cell): ApiQuery<CellParams>,
) -> Result<Json<FileVersion>, ApiError> {
    let key = read_key(&cell.key)?;
    let version = get_file_version::run(&registry, &table, &key, &cell.column).await?;
    Ok(Json(version))
}

#[utoipa::path(
    put,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}/tables/{table}/rows/file",
    operation_id = "writeFile",
    tag = "Browse",
    params(TableParams, FileParams),
    request_body(content = Vec<u8>, content_type = "application/octet-stream"),
    responses(
        (status = 200, description = "Saved", body = Affected),
        (status = 409, description = "The cell changed since it was read", body = ErrorBody),
        Refused,
    )
)]
async fn write(
    State(registry): State<Registry>,
    ApiPath(table): ApiPath<TableParams>,
    ApiQuery(cell): ApiQuery<FileParams>,
    content: Result<Bytes, BytesRejection>,
) -> Result<Json<Affected>, ApiError> {
    let key = read_key(&cell.key)?;
    let content = content.map_err(|_| ErrorCode::RequestInvalid)?;
    let (column, version) = (&cell.column, &cell.version);
    let written = write_file::run(&registry, &table, &key, column, version, content).await?;
    Ok(Json(written))
}
