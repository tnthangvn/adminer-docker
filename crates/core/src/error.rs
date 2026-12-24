use std::fmt;

use serde::Serialize;
use utoipa::ToSchema;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub enum ErrorCode {
    #[serde(rename = "AUTH.TOKEN_REQUIRED")]
    TokenRequired,
    #[serde(rename = "AUTH.FORBIDDEN_ORIGIN")]
    ForbiddenOrigin,
    #[serde(rename = "ROUTE.NOT_FOUND")]
    RouteNotFound,
    #[serde(rename = "REQUEST.INVALID")]
    RequestInvalid,
    #[serde(rename = "CONNECTION.NOT_FOUND")]
    ConnectionNotFound,
    #[serde(rename = "CONNECTION.UNREACHABLE")]
    Unreachable,
    #[serde(rename = "CONNECTION.TIMED_OUT")]
    TimedOut,
    #[serde(rename = "CONNECTION.LOGIN_FAILED")]
    LoginFailed,
    #[serde(rename = "CONNECTION.DATABASE_NOT_FOUND")]
    DatabaseNotFound,
    #[serde(rename = "CONNECTION.LOST")]
    ConnectionLost,
    #[serde(rename = "QUERY.FAILED")]
    QueryFailed,
    #[serde(rename = "INTERNAL.UNEXPECTED")]
    Unexpected,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppError {
    pub code: ErrorCode,
    pub message: Option<String>,
}

impl AppError {
    pub fn with_message(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: Some(message.into()),
        }
    }
}

impl From<ErrorCode> for AppError {
    fn from(code: ErrorCode) -> Self {
        Self {
            code,
            message: None,
        }
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.code.serialize(formatter)
    }
}

impl std::error::Error for AppError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displays_the_public_code() {
        let error = AppError::from(ErrorCode::ForbiddenOrigin);

        assert_eq!(error.to_string(), "AUTH.FORBIDDEN_ORIGIN");
    }
}
