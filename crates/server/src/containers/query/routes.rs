use axum::{
    Json,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
};
use ig_core::{ExplainRequest, QueryPlace, QueryPlan, QueryRequest, QueryResults};
use utoipa::IntoResponses;
use utoipa_axum::{router::OpenApiRouter, routes};

use super::actions::{cancel_query, explain_query, find_query_place, run_query};
use crate::{
    containers::connection::registry::Registry,
    engine::{
        error::{ApiError, ErrorBody},
        extract::{ApiJson, ApiPath},
    },
};

const MAX_BODY_BYTES: usize = 64 * 1024 * 1024;

#[derive(IntoResponses)]
#[expect(dead_code)]
enum Refused {
    #[response(status = 400, description = "Request is invalid")]
    Invalid(ErrorBody),
    #[response(status = 401, description = "Access token missing or wrong")]
    TokenRequired(ErrorBody),
    #[response(status = 403, description = "Host or origin not allowed")]
    Forbidden(ErrorBody),
    #[response(status = 404, description = "Connection not found")]
    NotFound(ErrorBody),
    #[response(
        status = 409,
        description = "Query was cancelled, or a sign-in step is needed"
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
        .routes(routes!(run))
        .routes(routes!(cancel))
        .routes(routes!(explain))
        .routes(routes!(place))
        .routes(routes!(run_on_server))
        .routes(routes!(cancel_on_server))
        .routes(routes!(explain_on_server))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/{database}/query",
    operation_id = "runQuery",
    tag = "Query",
    params(("connectionId" = String, Path), ("database" = String, Path)),
    request_body = QueryRequest,
    responses((status = 200, description = "OK", body = QueryResults), Refused)
)]
async fn run(
    State(registry): State<Registry>,
    ApiPath((id, database)): ApiPath<(String, String)>,
    ApiJson(request): ApiJson<QueryRequest>,
) -> Result<Json<QueryResults>, ApiError> {
    let results = run_query::run(&registry, &id, Some(&database), &request).await?;
    Ok(Json(results))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/{database}/query/{queryId}/cancel",
    operation_id = "cancelQuery",
    tag = "Query",
    params(
        ("connectionId" = String, Path),
        ("database" = String, Path),
        ("queryId" = String, Path),
    ),
    responses((status = 204, description = "Cancelled, or already finished"), Refused)
)]
async fn cancel(
    State(registry): State<Registry>,
    ApiPath((id, _database, query_id)): ApiPath<(String, String, String)>,
) -> Result<StatusCode, ApiError> {
    cancel_query::run(&registry, &id, &query_id)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/{database}/query/explain",
    operation_id = "explainQuery",
    tag = "Query",
    params(("connectionId" = String, Path), ("database" = String, Path)),
    request_body = ExplainRequest,
    responses((status = 200, description = "OK", body = QueryPlan), Refused)
)]
async fn explain(
    State(registry): State<Registry>,
    ApiPath((id, database)): ApiPath<(String, String)>,
    ApiJson(request): ApiJson<ExplainRequest>,
) -> Result<Json<QueryPlan>, ApiError> {
    let plan = explain_query::run(&registry, &id, Some(&database), &request).await?;
    Ok(Json(plan))
}

#[utoipa::path(
    get,
    path = "/connections/{connectionId}/query/place",
    operation_id = "getQueryPlace",
    tag = "Query",
    params(("connectionId" = String, Path)),
    responses((status = 200, description = "OK", body = QueryPlace), Refused)
)]
async fn place(
    State(registry): State<Registry>,
    ApiPath(id): ApiPath<String>,
) -> Result<Json<QueryPlace>, ApiError> {
    Ok(Json(find_query_place::run(&registry, &id).await?))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/query",
    operation_id = "runServerQuery",
    tag = "Query",
    params(("connectionId" = String, Path)),
    request_body = QueryRequest,
    responses((status = 200, description = "OK", body = QueryResults), Refused)
)]
async fn run_on_server(
    State(registry): State<Registry>,
    ApiPath(id): ApiPath<String>,
    ApiJson(request): ApiJson<QueryRequest>,
) -> Result<Json<QueryResults>, ApiError> {
    let results = run_query::run(&registry, &id, None, &request).await?;
    Ok(Json(results))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/query/{queryId}/cancel",
    operation_id = "cancelServerQuery",
    tag = "Query",
    params(("connectionId" = String, Path), ("queryId" = String, Path)),
    responses((status = 204, description = "Cancelled, or already finished"), Refused)
)]
async fn cancel_on_server(
    State(registry): State<Registry>,
    ApiPath((id, query_id)): ApiPath<(String, String)>,
) -> Result<StatusCode, ApiError> {
    cancel_query::run(&registry, &id, &query_id)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/query/explain",
    operation_id = "explainServerQuery",
    tag = "Query",
    params(("connectionId" = String, Path)),
    request_body = ExplainRequest,
    responses((status = 200, description = "OK", body = QueryPlan), Refused)
)]
async fn explain_on_server(
    State(registry): State<Registry>,
    ApiPath(id): ApiPath<String>,
    ApiJson(request): ApiJson<ExplainRequest>,
) -> Result<Json<QueryPlan>, ApiError> {
    let plan = explain_query::run(&registry, &id, None, &request).await?;
    Ok(Json(plan))
}
