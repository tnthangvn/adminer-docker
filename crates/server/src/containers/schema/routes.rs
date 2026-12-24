use axum::{Json, extract::State};
use ig_core::{SchemaGraph, Structure, TablePath};
use utoipa_axum::{router::OpenApiRouter, routes};

use super::actions::{get_graph, get_structure};
use crate::{
    containers::connection::registry::Registry,
    engine::{
        error::{ApiError, ErrorBody},
        extract::ApiPath,
    },
};

pub fn router() -> OpenApiRouter<Registry> {
    OpenApiRouter::new()
        .routes(routes!(graph))
        .routes(routes!(structure))
}

#[utoipa::path(
    get,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}/graph",
    operation_id = "getSchemaGraph",
    tag = "Schema",
    params(
        ("connectionId" = String, Path),
        ("database" = String, Path),
        ("schema" = String, Path),
    ),
    responses(
        (status = 200, description = "OK", body = SchemaGraph),
        (status = 400, description = "Request is invalid", body = ErrorBody),
        (status = 401, description = "Access token missing or wrong", body = ErrorBody),
        (status = 403, description = "Host or origin not allowed", body = ErrorBody),
        (status = 404, description = "Connection not found", body = ErrorBody),
        (status = 422, description = "Refused by the database", body = ErrorBody),
        (status = 502, description = "Server unreachable or connection lost", body = ErrorBody),
        (status = 504, description = "Server did not answer in time", body = ErrorBody),
    )
)]
async fn graph(
    State(registry): State<Registry>,
    ApiPath((id, database, schema)): ApiPath<(String, String, String)>,
) -> Result<Json<SchemaGraph>, ApiError> {
    let graph = get_graph::run(&registry, &id, &database, &schema).await?;
    Ok(Json(graph))
}

#[utoipa::path(
    get,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}/tables/{table}/structure",
    operation_id = "getTableStructure",
    tag = "Schema",
    params(
        ("connectionId" = String, Path),
        ("database" = String, Path),
        ("schema" = String, Path),
        ("table" = String, Path),
    ),
    responses(
        (status = 200, description = "OK", body = Structure),
        (status = 400, description = "Request is invalid", body = ErrorBody),
        (status = 401, description = "Access token missing or wrong", body = ErrorBody),
        (status = 403, description = "Host or origin not allowed", body = ErrorBody),
        (status = 404, description = "Connection or table not found", body = ErrorBody),
        (status = 422, description = "Refused by the database", body = ErrorBody),
        (status = 502, description = "Server unreachable or connection lost", body = ErrorBody),
        (status = 504, description = "Server did not answer in time", body = ErrorBody),
    )
)]
async fn structure(
    State(registry): State<Registry>,
    ApiPath((id, database, schema, table)): ApiPath<(String, String, String, String)>,
) -> Result<Json<Structure>, ApiError> {
    let table = TablePath {
        database: &database,
        schema: &schema,
        table: &table,
    };
    Ok(Json(get_structure::run(&registry, &id, table).await?))
}
