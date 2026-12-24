use std::{net::SocketAddr, sync::Arc};

use axum::{
    Json,
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode, header::RETRY_AFTER},
    response::{IntoResponse, Response},
};
use ig_core::ErrorCode;
use serde::Deserialize;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use super::session_routes::SessionToken;
use crate::engine::{
    attempts::Refusal,
    config::ServerConfig,
    error::{ApiError, ErrorBody},
    extract::ApiJson,
    guard::bearer_token,
    network::LoginError,
};

#[derive(Deserialize, ToSchema)]
pub struct AccessPasswordInput {
    #[schema(write_only)]
    password: String,
}

pub fn router() -> OpenApiRouter<Arc<ServerConfig>> {
    OpenApiRouter::new().routes(routes!(log_in, log_out))
}

#[utoipa::path(
    post,
    path = "/session/password",
    operation_id = "logInWithPassword",
    tag = "Setting",
    description = "Only exists when the app is open to the network",
    request_body = AccessPasswordInput,
    responses(
        (status = 200, description = "OK", body = SessionToken),
        (status = 400, description = "Request is invalid", body = ErrorBody),
        (status = 401, description = "Password wrong", body = ErrorBody),
        (status = 403, description = "Host or origin not allowed", body = ErrorBody),
        (status = 404, description = "The app is not open to the network", body = ErrorBody),
        (status = 429, description = "Too many wrong passwords, wait for the seconds in Retry-After", body = ErrorBody),
    )
)]
async fn log_in(
    State(config): State<Arc<ServerConfig>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    ApiJson(input): ApiJson<AccessPasswordInput>,
) -> Response {
    let Some(network) = &config.network else {
        return ApiError::from(ErrorCode::RouteNotFound).into_response();
    };
    match network.log_in(peer.ip(), &input.password) {
        Ok(token) => Json(SessionToken { token }).into_response(),
        Err(LoginError::Refused(Refusal::Wrong)) => {
            ApiError::from(ErrorCode::AccessPasswordWrong).into_response()
        }
        Err(LoginError::Refused(Refusal::Wait(wait))) => {
            let seconds = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
            let error = ApiError::from(ErrorCode::TooManyAttempts);
            ([(RETRY_AFTER, seconds.to_string())], error).into_response()
        }
        Err(LoginError::NoRandomness) => ApiError::from(ErrorCode::Unexpected).into_response(),
    }
}

#[utoipa::path(
    delete,
    path = "/session/password",
    operation_id = "logOutOfPassword",
    tag = "Setting",
    description = "Ends the session in the Authorization header. Only exists when the app is open to the network",
    responses(
        (status = 204, description = "The session no longer works"),
        (status = 403, description = "Host or origin not allowed", body = ErrorBody),
        (status = 404, description = "The app is not open to the network", body = ErrorBody),
    )
)]
async fn log_out(
    State(config): State<Arc<ServerConfig>>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let network = config.network.as_ref().ok_or(ErrorCode::RouteNotFound)?;
    if let Some(token) = bearer_token(&headers) {
        network.log_out(token);
    }
    Ok(StatusCode::NO_CONTENT)
}
