use std::sync::Arc;

use axum::{Json, extract::State};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use super::actions::exchange_session_code;
use crate::engine::{
    config::ServerConfig,
    error::{ApiError, ErrorBody},
    extract::ApiJson,
};

#[derive(Deserialize, ToSchema)]
pub struct SessionCode {
    #[schema(write_only)]
    code: String,
}

#[derive(Serialize, ToSchema)]
pub struct SessionToken {
    pub(super) token: String,
}

pub fn router() -> OpenApiRouter<Arc<ServerConfig>> {
    OpenApiRouter::new().routes(routes!(exchange))
}

#[utoipa::path(
    post,
    path = "/session",
    operation_id = "exchangeSessionCode",
    tag = "Setting",
    request_body = SessionCode,
    responses(
        (status = 200, description = "OK", body = SessionToken),
        (status = 400, description = "Request is invalid", body = ErrorBody),
        (status = 401, description = "Code wrong, used or expired", body = ErrorBody),
        (status = 403, description = "Host or origin not allowed", body = ErrorBody),
    )
)]
async fn exchange(
    State(config): State<Arc<ServerConfig>>,
    ApiJson(request): ApiJson<SessionCode>,
) -> Result<Json<SessionToken>, ApiError> {
    let token = exchange_session_code::run(&config, &request.code)?;
    Ok(Json(SessionToken { token }))
}
