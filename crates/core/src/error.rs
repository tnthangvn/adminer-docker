use std::fmt;

use serde::Serialize;
use utoipa::ToSchema;

use crate::ImportProgress;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub enum ErrorCode {
    #[serde(rename = "AUTH.TOKEN_REQUIRED")]
    TokenRequired,
    #[serde(rename = "AUTH.FORBIDDEN_ORIGIN")]
    ForbiddenOrigin,
    #[serde(rename = "AUTH.PASSWORD_REQUIRED")]
    AccessPasswordRequired,
    #[serde(rename = "AUTH.PASSWORD_WRONG")]
    AccessPasswordWrong,
    #[serde(rename = "AUTH.TOO_MANY_ATTEMPTS")]
    TooManyAttempts,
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
    #[serde(rename = "CONNECTION.SIGN_IN_NOT_SUPPORTED")]
    SignInNotSupported,
    #[serde(rename = "CONNECTION.DATABASE_NOT_FOUND")]
    DatabaseNotFound,
    #[serde(rename = "CONNECTION.FILE_NOT_FOUND")]
    FileNotFound,
    #[serde(rename = "CONNECTION.FILE_NOT_A_DATABASE")]
    FileNotADatabase,
    #[serde(rename = "CONNECTION.FILE_NOT_ALLOWED")]
    FileNotAllowed,
    #[serde(rename = "CONNECTION.LOST")]
    ConnectionLost,
    #[serde(rename = "CONNECTION.PASSWORD_NEEDED")]
    PasswordNeeded,
    #[serde(rename = "CONNECTION.UNSUPPORTED")]
    Unsupported,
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
    #[serde(rename = "SSH.PASSPHRASE_WRONG")]
    PassphraseWrong,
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
    #[serde(rename = "DATABASE.IN_USE")]
    DatabaseInUse,
    #[serde(rename = "DATABASE.PROTECTED")]
    DatabaseProtected,
    #[serde(rename = "DATABASE.EXISTS")]
    DatabaseExists,
    #[serde(rename = "DATABASE.NAME_INVALID")]
    DatabaseNameInvalid,
    #[serde(rename = "DATABASE.NOT_PERMITTED")]
    DatabaseNotPermitted,
    #[serde(rename = "DATABASE.TEMPLATE_IN_USE")]
    DatabaseTemplateInUse,
    #[serde(rename = "DATABASE.LOCALE_INVALID")]
    DatabaseLocaleInvalid,
    #[serde(rename = "DATABASE.CHANGED")]
    DatabaseChanged,
    #[serde(rename = "TABLE.NOT_FOUND")]
    TableNotFound,
    #[serde(rename = "TABLE.EXISTS")]
    TableExists,
    #[serde(rename = "TABLE.CHANGED")]
    TableChanged,
    #[serde(rename = "ROW.NOT_FOUND")]
    RowNotFound,
    #[serde(rename = "ROW.CHANGED")]
    RowChanged,
    #[serde(rename = "ROW.NO_KEY")]
    RowNoKey,
    #[serde(rename = "KEY.NOT_FOUND")]
    KeyNotFound,
    #[serde(rename = "KEY.EXISTS")]
    KeyExists,
    #[serde(rename = "KEY.FIELD_EXISTS")]
    KeyFieldExists,
    #[serde(rename = "KEY.WRONG_TYPE")]
    KeyWrongType,
    #[serde(rename = "QUERY.FAILED")]
    QueryFailed,
    #[serde(rename = "QUERY.CANCELLED")]
    QueryCancelled,
    #[serde(rename = "IMPORT.UNREADABLE")]
    ImportUnreadable,
    #[serde(rename = "IMPORT.ARCHIVE_NEEDS_POSTGRES")]
    ArchiveNeedsPostgres,
    #[serde(rename = "IMPORT.ARCHIVE_VERSION")]
    ArchiveVersion,
    #[serde(rename = "IMPORT.ARCHIVE_ORDER")]
    ArchiveOrder,
    #[serde(rename = "IMPORT.TAR_ARCHIVE")]
    TarArchive,
    #[serde(rename = "IMPORT.UNKNOWN_FORMAT")]
    UnknownFormat,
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
    pub progress: Option<Box<ImportProgress>>,
}

impl AppError {
    pub fn with_message(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            message: Some(message.into()),
            ..code.into()
        }
    }

    pub fn with_host_key(code: ErrorCode, host_key: HostKey) -> Self {
        Self {
            host_key: Some(host_key),
            ..code.into()
        }
    }

    pub fn with_progress(self, progress: ImportProgress) -> Self {
        Self {
            progress: Some(Box::new(progress)),
            ..self
        }
    }
}

impl From<ErrorCode> for AppError {
    fn from(code: ErrorCode) -> Self {
        Self {
            code,
            message: None,
            host_key: None,
            progress: None,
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
