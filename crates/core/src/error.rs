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
    #[serde(rename = "INTERNAL.UNEXPECTED")]
    Unexpected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppError {
    pub code: ErrorCode,
}

impl From<ErrorCode> for AppError {
    fn from(code: ErrorCode) -> Self {
        Self { code }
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
