use axum::{Json, extract::State};
use ig_core::{Database, DatabaseDeletion, DatabaseResults, DatabaseSize, Schema, Table};
use utoipa_axum::{router::OpenApiRouter, routes};

use super::{
    actions::{delete_databases, list_database_sizes, list_databases, list_schemas, list_tables},
    database_routes, file_routes,
    row_routes::{self, Refused},
};
use crate::{
    containers::connection::registry::Registry,
    engine::{
        error::{ApiError, ErrorBody},
        extract::{ApiJson, ApiPath},
    },
};

pub fn router() -> OpenApiRouter<Registry> {
    OpenApiRouter::new()
        .routes(routes!(databases))
        .routes(routes!(database_sizes))
        .routes(routes!(delete))
        .routes(routes!(schemas))
        .routes(routes!(tables))
        .merge(database_routes::router())
        .merge(row_routes::router())
        .merge(file_routes::router())
}

#[utoipa::path(
    get,
    path = "/connections/{connectionId}/databases",
    operation_id = "listDatabases",
    tag = "Browse",
    params(
        ("connectionId" = String, Path),
    ),
    responses(
        (status = 200, description = "OK", body = Vec<Database>),
        (status = 400, description = "Request is invalid", body = ErrorBody),
        (status = 401, description = "Access token missing or wrong", body = ErrorBody),
        (status = 403, description = "Host or origin not allowed", body = ErrorBody),
        (status = 404, description = "Connection not found", body = ErrorBody),
        (status = 422, description = "Refused by the database", body = ErrorBody),
        (status = 502, description = "Server unreachable or connection lost", body = ErrorBody),
        (status = 504, description = "Server did not answer in time", body = ErrorBody),
    )
)]
async fn databases(
    State(registry): State<Registry>,
    ApiPath(id): ApiPath<String>,
) -> Result<Json<Vec<Database>>, ApiError> {
    Ok(Json(list_databases::run(&registry, &id).await?))
}

#[utoipa::path(
    get,
    path = "/connections/{connectionId}/database-sizes",
    operation_id = "listDatabaseSizes",
    tag = "Browse",
    params(
        ("connectionId" = String, Path),
    ),
    responses(
        (status = 200, description = "OK", body = Vec<DatabaseSize>),
        (status = 400, description = "Request is invalid", body = ErrorBody),
        (status = 401, description = "Access token missing or wrong", body = ErrorBody),
        (status = 403, description = "Host or origin not allowed", body = ErrorBody),
        (status = 404, description = "Connection not found", body = ErrorBody),
        (status = 422, description = "Refused by the database", body = ErrorBody),
        (status = 502, description = "Server unreachable or connection lost", body = ErrorBody),
        (status = 504, description = "Server did not answer in time", body = ErrorBody),
    )
)]
async fn database_sizes(
    State(registry): State<Registry>,
    ApiPath(id): ApiPath<String>,
) -> Result<Json<Vec<DatabaseSize>>, ApiError> {
    Ok(Json(list_database_sizes::run(&registry, &id).await?))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/delete",
    operation_id = "deleteDatabases",
    tag = "Browse",
    params(
        ("connectionId" = String, Path),
    ),
    request_body = DatabaseDeletion,
    responses((status = 200, description = "OK", body = DatabaseResults), Refused)
)]
async fn delete(
    State(registry): State<Registry>,
    ApiPath(id): ApiPath<String>,
    ApiJson(request): ApiJson<DatabaseDeletion>,
) -> Result<Json<DatabaseResults>, ApiError> {
    Ok(Json(delete_databases::run(&registry, &id, request).await?))
}

#[utoipa::path(
    get,
    path = "/connections/{connectionId}/databases/{database}/schemas",
    operation_id = "listSchemas",
    tag = "Browse",
    params(
        ("connectionId" = String, Path),
        ("database" = String, Path),
    ),
    responses(
        (status = 200, description = "OK", body = Vec<Schema>),
        (status = 400, description = "Request is invalid", body = ErrorBody),
        (status = 401, description = "Access token missing or wrong", body = ErrorBody),
        (status = 403, description = "Host or origin not allowed", body = ErrorBody),
        (status = 404, description = "Connection not found", body = ErrorBody),
        (status = 422, description = "Refused by the database", body = ErrorBody),
        (status = 502, description = "Server unreachable or connection lost", body = ErrorBody),
        (status = 504, description = "Server did not answer in time", body = ErrorBody),
    )
)]
async fn schemas(
    State(registry): State<Registry>,
    ApiPath((id, database)): ApiPath<(String, String)>,
) -> Result<Json<Vec<Schema>>, ApiError> {
    Ok(Json(list_schemas::run(&registry, &id, &database).await?))
}

#[utoipa::path(
    get,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}/tables",
    operation_id = "listTables",
    tag = "Browse",
    params(
        ("connectionId" = String, Path),
        ("database" = String, Path),
        ("schema" = String, Path),
    ),
    responses(
        (status = 200, description = "OK", body = Vec<Table>),
        (status = 400, description = "Request is invalid", body = ErrorBody),
        (status = 401, description = "Access token missing or wrong", body = ErrorBody),
        (status = 403, description = "Host or origin not allowed", body = ErrorBody),
        (status = 404, description = "Connection not found", body = ErrorBody),
        (status = 422, description = "Refused by the database", body = ErrorBody),
        (status = 502, description = "Server unreachable or connection lost", body = ErrorBody),
        (status = 504, description = "Server did not answer in time", body = ErrorBody),
    )
)]
async fn tables(
    State(registry): State<Registry>,
    ApiPath((id, database, schema)): ApiPath<(String, String, String)>,
) -> Result<Json<Vec<Table>>, ApiError> {
    let tables = list_tables::run(&registry, &id, &database, &schema).await?;
    Ok(Json(tables))
}
