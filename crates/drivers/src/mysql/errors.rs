use std::io;

use ig_core::{AppError, ErrorCode};
use mysql_async::{DriverError, Error, IoError};

const ACCESS_DENIED: u16 = 1045;
const WITHOUT_PASSWORD: &str = "(using password: NO)";
pub const NOT_UNDONE: &str = "Some changes are saved and were not undone, because their tables \
    have no transactions (MyISAM, MEMORY and others).";

pub fn denies_access(error: &Error) -> bool {
    matches!(error, Error::Server(error) if error.code == ACCESS_DENIED)
}

pub fn while_connecting(error: &Error, has_password: bool) -> AppError {
    match error {
        Error::Server(error)
            if !has_password
                && error.code == ACCESS_DENIED
                && error.message.ends_with(WITHOUT_PASSWORD) =>
        {
            ErrorCode::PasswordRequired.into()
        }
        Error::Server(error) => AppError::with_message(classify(error.code), &error.message),
        Error::Io(IoError::Io(error)) if error.kind() == io::ErrorKind::TimedOut => {
            ErrorCode::TimedOut.into()
        }
        Error::Driver(DriverError::UnknownAuthPlugin { name }) => AppError::with_message(
            ErrorCode::LoginFailed,
            format!("Access denied, or the account uses '{name}', which is not supported"),
        ),
        Error::Driver(
            error @ (DriverError::MysqlOldPasswordDisabled | DriverError::CleartextPluginDisabled),
        ) => AppError::with_message(ErrorCode::LoginFailed, error.to_string()),
        _ => ErrorCode::Unreachable.into(),
    }
}

pub fn while_querying(error: &Error) -> AppError {
    match error {
        Error::Server(error) => AppError::with_message(classify(error.code), &error.message),
        Error::Io(_) | Error::Driver(DriverError::ConnectionClosed) => {
            ErrorCode::ConnectionLost.into()
        }
        Error::Driver(
            error @ (DriverError::StmtParamsMismatch { .. }
            | DriverError::StmtParamsNumberExceedsLimit { .. }
            | DriverError::MixedParams),
        ) => refused(error.to_string()),
        _ => ErrorCode::QueryFailed.into(),
    }
}

pub fn refuses_tls(error: &Error) -> bool {
    match error {
        Error::Driver(DriverError::NoClientSslFlagFromServer) | Error::Io(IoError::Tls(_)) => true,
        Error::Io(IoError::Io(error)) => {
            let source = error.get_ref();
            source.is_some_and(|source| source.is::<rustls::Error>())
        }
        _ => false,
    }
}

pub fn not_undone(error: AppError) -> AppError {
    let lines = [error.message.as_deref(), Some(NOT_UNDONE)];
    let message = lines.into_iter().flatten().collect::<Vec<_>>().join("\n");
    AppError {
        message: Some(message),
        ..error
    }
}

pub fn refused(message: impl Into<String>) -> AppError {
    AppError::with_message(ErrorCode::QueryFailed, message)
}

fn classify(code: u16) -> ErrorCode {
    match code {
        ACCESS_DENIED | 1130 | 1251 | 1275 | 1698 | 1862 | 2059 | 3118 | 4151 => {
            ErrorCode::LoginFailed
        }
        1008 | 1049 => ErrorCode::DatabaseNotFound,
        1053 | 1077 | 1079 | 1927 | 3169 | 4031 => ErrorCode::ConnectionLost,
        _ => ErrorCode::QueryFailed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_server_errors() {
        let cases = [
            (1045, ErrorCode::LoginFailed),
            (3118, ErrorCode::LoginFailed),
            (1008, ErrorCode::DatabaseNotFound),
            (1049, ErrorCode::DatabaseNotFound),
            (1053, ErrorCode::ConnectionLost),
            (1927, ErrorCode::ConnectionLost),
            (1040, ErrorCode::QueryFailed),
            (1064, ErrorCode::QueryFailed),
            (1205, ErrorCode::QueryFailed),
        ];

        for (code, expected) in cases {
            assert_eq!(classify(code), expected, "{code}");
        }
    }
}
