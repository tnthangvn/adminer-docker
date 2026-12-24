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
    #[serde(rename = "CONNECTION.PASSWORD_NEEDED")]
    PasswordNeeded,
    #[serde(rename = "PROFILE.NOT_FOUND")]
    ProfileNotFound,
    #[serde(rename = "PROFILE.PASSWORD_REQUIRED")]
    PasswordRequired,
    #[serde(rename = "STORE.UNREADABLE")]
    StoreUnreadable,
    #[serde(rename = "STORE.READABLE")]
    StoreReadable,
    #[serde(rename = "SSH.UNREACHABLE")]
    SshUnreachable,
    #[serde(rename = "SSH.LOGIN_FAILED")]
    SshLoginFailed,
    #[serde(rename = "SSH.PASSPHRASE_REQUIRED")]
    PassphraseRequired,
    #[serde(rename = "SSH.KEY_UNREADABLE")]
    KeyUnreadable,
    #[serde(rename = "SSH.KNOWN_HOSTS_UNAVAILABLE")]
    KnownHostsUnavailable,
    #[serde(rename = "SSH.HOST_NOT_OFFERED")]
    HostNotOffered,
    #[serde(rename = "SSH.HOST_UNKNOWN")]
    HostUnknown,
    #[serde(rename = "SSH.HOST_CHANGED")]
    HostChanged,
    #[serde(rename = "TABLE.NOT_FOUND")]
    TableNotFound,
    #[serde(rename = "ROW.NOT_FOUND")]
    RowNotFound,
    #[serde(rename = "ROW.CHANGED")]
    RowChanged,
    #[serde(rename = "ROW.NO_KEY")]
    RowNoKey,
    #[serde(rename = "QUERY.FAILED")]
    QueryFailed,
    #[serde(rename = "INTERNAL.UNEXPECTED")]
    Unexpected,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct HostKey {
    pub host: String,
    pub port: u16,
    pub algorithm: String,
    pub fingerprint: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppError {
    pub code: ErrorCode,
    pub message: Option<String>,
    pub host_key: Option<HostKey>,
}

impl AppError {
    pub fn with_message(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: Some(message.into()),
            host_key: None,
        }
    }

    pub fn with_host_key(code: ErrorCode, host_key: HostKey) -> Self {
        Self {
            code,
            message: None,
            host_key: Some(host_key),
        }
    }
}

impl From<ErrorCode> for AppError {
    fn from(code: ErrorCode) -> Self {
        Self {
            code,
            message: None,
            host_key: None,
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
