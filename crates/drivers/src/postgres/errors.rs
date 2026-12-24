use std::{error::Error as _, io};

use ig_core::{AppError, ErrorCode};
use tokio_postgres::{Error, error::SqlState};

const PASSWORD_MISSING: &str = "password missing";

pub fn while_connecting(error: &Error) -> AppError {
    from_database(error).unwrap_or_else(|| {
        let source = error.source();
        if source.is_some_and(|source| source.to_string() == PASSWORD_MISSING) {
            return ErrorCode::PasswordRequired.into();
        }
        let io_error = source.and_then(|source| source.downcast_ref::<io::Error>());
        match io_error {
            Some(error) if error.kind() == io::ErrorKind::TimedOut => ErrorCode::TimedOut.into(),
            _ => ErrorCode::Unreachable.into(),
        }
    })
}

pub fn while_querying(error: &Error) -> AppError {
    from_database(error).unwrap_or_else(|| {
        if error.is_closed() {
            ErrorCode::ConnectionLost.into()
        } else {
            ErrorCode::QueryFailed.into()
        }
    })
}

pub fn describe(error: &Error) -> String {
    let Some(error) = error.as_db_error() else {
        return error.to_string();
    };
    let place = error.where_().filter(|place| place.starts_with("COPY "));
    [Some(error.message()), error.detail(), place]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n")
}

fn from_database(error: &Error) -> Option<AppError> {
    let error = error.as_db_error()?;
    Some(AppError::with_message(
        classify(error.code()),
        error.message(),
    ))
}

fn classify(state: &SqlState) -> ErrorCode {
    match *state {
        SqlState::INVALID_PASSWORD | SqlState::INVALID_AUTHORIZATION_SPECIFICATION => {
            ErrorCode::LoginFailed
        }
        SqlState::INVALID_CATALOG_NAME => ErrorCode::DatabaseNotFound,
        SqlState::ADMIN_SHUTDOWN
        | SqlState::CRASH_SHUTDOWN
        | SqlState::CONNECTION_FAILURE
        | SqlState::CONNECTION_DOES_NOT_EXIST => ErrorCode::ConnectionLost,
        _ => ErrorCode::QueryFailed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_sql_states() {
        let cases = [
            ("28P01", ErrorCode::LoginFailed),
            ("28000", ErrorCode::LoginFailed),
            ("3D000", ErrorCode::DatabaseNotFound),
            ("57P01", ErrorCode::ConnectionLost),
            ("57P02", ErrorCode::ConnectionLost),
            ("08006", ErrorCode::ConnectionLost),
            ("08003", ErrorCode::ConnectionLost),
            ("42501", ErrorCode::QueryFailed),
            ("53300", ErrorCode::QueryFailed),
        ];

        for (state, expected) in cases {
            assert_eq!(classify(&SqlState::from_code(state)), expected, "{state}");
        }
    }
}
