use axum::{
    Json,
    extract::rejection::{JsonRejection, PathRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use ig_core::{AppError, ErrorCode};
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Serialize, ToSchema)]
pub struct ErrorBody {
    error: ErrorDetail,
}

#[derive(Serialize, ToSchema)]
pub struct ErrorDetail {
    code: ErrorCode,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

pub struct ApiError(AppError);

impl From<AppError> for ApiError {
    fn from(error: AppError) -> Self {
        Self(error)
    }
}

impl From<ErrorCode> for ApiError {
    fn from(code: ErrorCode) -> Self {
        Self(code.into())
    }
}

impl From<JsonRejection> for ApiError {
    fn from(_: JsonRejection) -> Self {
        ErrorCode::RequestInvalid.into()
    }
}

impl From<PathRejection> for ApiError {
    fn from(_: PathRejection) -> Self {
        ErrorCode::RequestInvalid.into()
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let AppError { code, message } = self.0;
        let status = match code {
            ErrorCode::TokenRequired => StatusCode::UNAUTHORIZED,
            ErrorCode::ForbiddenOrigin => StatusCode::FORBIDDEN,
            ErrorCode::RequestInvalid => StatusCode::BAD_REQUEST,
            ErrorCode::RouteNotFound | ErrorCode::ConnectionNotFound => StatusCode::NOT_FOUND,
            ErrorCode::LoginFailed | ErrorCode::DatabaseNotFound | ErrorCode::QueryFailed => {
                StatusCode::UNPROCESSABLE_ENTITY
            }
            ErrorCode::Unreachable | ErrorCode::ConnectionLost => StatusCode::BAD_GATEWAY,
            ErrorCode::TimedOut => StatusCode::GATEWAY_TIMEOUT,
            ErrorCode::Unexpected => StatusCode::INTERNAL_SERVER_ERROR,
        };
        let body = ErrorBody {
            error: ErrorDetail { code, message },
        };
        (status, Json(body)).into_response()
    }
}
