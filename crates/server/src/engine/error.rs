use axum::{
    Json,
    extract::rejection::{JsonRejection, PathRejection, QueryRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use ig_core::{AppError, ErrorCode, HostKey};
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Serialize, ToSchema)]
pub struct ErrorBody {
    error: ErrorDetail,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ErrorDetail {
    code: ErrorCode,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    host_key: Option<HostKey>,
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

impl From<QueryRejection> for ApiError {
    fn from(_: QueryRejection) -> Self {
        ErrorCode::RequestInvalid.into()
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let AppError {
            code,
            message,
            host_key,
        } = self.0;
        let status = match code {
            ErrorCode::TokenRequired => StatusCode::UNAUTHORIZED,
            ErrorCode::ForbiddenOrigin => StatusCode::FORBIDDEN,
            ErrorCode::RequestInvalid => StatusCode::BAD_REQUEST,
            ErrorCode::RouteNotFound
            | ErrorCode::ConnectionNotFound
            | ErrorCode::ProfileNotFound
            | ErrorCode::TableNotFound
            | ErrorCode::RowNotFound => StatusCode::NOT_FOUND,
            ErrorCode::RowChanged
            | ErrorCode::PasswordNeeded
            | ErrorCode::StoreReadable
            | ErrorCode::HostUnknown
            | ErrorCode::HostNotOffered
            | ErrorCode::HostChanged => StatusCode::CONFLICT,
            ErrorCode::LoginFailed
            | ErrorCode::DatabaseNotFound
            | ErrorCode::PasswordRequired
            | ErrorCode::SshLoginFailed
            | ErrorCode::PassphraseRequired
            | ErrorCode::KeyUnreadable
            | ErrorCode::RowNoKey
            | ErrorCode::QueryFailed => StatusCode::UNPROCESSABLE_ENTITY,
            ErrorCode::Unreachable | ErrorCode::ConnectionLost | ErrorCode::SshUnreachable => {
                StatusCode::BAD_GATEWAY
            }
            ErrorCode::TimedOut => StatusCode::GATEWAY_TIMEOUT,
            ErrorCode::Unexpected
            | ErrorCode::StoreUnreadable
            | ErrorCode::KnownHostsUnavailable => StatusCode::INTERNAL_SERVER_ERROR,
        };
        let body = ErrorBody {
            error: ErrorDetail {
                code,
                message,
                host_key,
            },
        };
        (status, Json(body)).into_response()
    }
}
