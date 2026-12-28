use axum::{
    Json,
    extract::rejection::{JsonRejection, PathRejection, QueryRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use ig_core::{AppError, ErrorCode, HostKey, ImportProgress};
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
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<ImportProgress>)]
    progress: Option<Box<ImportProgress>>,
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
            progress,
        } = self.0;
        let status = match code {
            ErrorCode::TokenRequired
            | ErrorCode::AccessPasswordRequired
            | ErrorCode::AccessPasswordWrong => StatusCode::UNAUTHORIZED,
            ErrorCode::TooManyAttempts => StatusCode::TOO_MANY_REQUESTS,
            ErrorCode::ForbiddenOrigin | ErrorCode::FileNotAllowed => StatusCode::FORBIDDEN,
            ErrorCode::RequestInvalid => StatusCode::BAD_REQUEST,
            ErrorCode::RouteNotFound
            | ErrorCode::ConnectionNotFound
            | ErrorCode::ProfileNotFound
            | ErrorCode::FileNotFound
            | ErrorCode::TableNotFound
            | ErrorCode::RowNotFound
            | ErrorCode::KeyNotFound => StatusCode::NOT_FOUND,
            ErrorCode::RowChanged
            | ErrorCode::TableExists
            | ErrorCode::TableChanged
            | ErrorCode::DatabaseInUse
            | ErrorCode::DatabaseExists
            | ErrorCode::DatabaseTemplateInUse
            | ErrorCode::DatabaseChanged
            | ErrorCode::KeyExists
            | ErrorCode::KeyFieldExists
            | ErrorCode::PasswordNeeded
            | ErrorCode::StoreReadable
            | ErrorCode::HostUnknown
            | ErrorCode::HostNotOffered
            | ErrorCode::HostChanged
            | ErrorCode::QueryCancelled => StatusCode::CONFLICT,
            ErrorCode::LoginFailed
            | ErrorCode::SignInNotSupported
            | ErrorCode::DatabaseNotFound
            | ErrorCode::DatabaseProtected
            | ErrorCode::DatabaseNameInvalid
            | ErrorCode::DatabaseNotPermitted
            | ErrorCode::DatabaseLocaleInvalid
            | ErrorCode::FileNotADatabase
            | ErrorCode::PasswordRequired
            | ErrorCode::SshLoginFailed
            | ErrorCode::PassphraseRequired
            | ErrorCode::PassphraseWrong
            | ErrorCode::KeyUnreadable
            | ErrorCode::RowNoKey
            | ErrorCode::KeyWrongType
            | ErrorCode::Unsupported
            | ErrorCode::ImportUnreadable
            | ErrorCode::ArchiveNeedsPostgres
            | ErrorCode::ArchiveVersion
            | ErrorCode::ArchiveOrder
            | ErrorCode::TarArchive
            | ErrorCode::UnknownFormat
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
                progress,
            },
        };
        (status, Json(body)).into_response()
    }
}
