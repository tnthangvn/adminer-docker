use ig_core::{AppError, ErrorCode};
use rusqlite::{Error, ErrorCode as SqliteCode};

const TURNED_OFF: &str = "ATTACH, VACUUM INTO and load_extension are turned off";

pub fn from_sqlite(error: Error) -> AppError {
    match error.sqlite_error_code() {
        Some(SqliteCode::NotADatabase) => return ErrorCode::FileNotADatabase.into(),
        Some(SqliteCode::OperationInterrupted) => return ErrorCode::QueryCancelled.into(),
        Some(SqliteCode::AuthorizationForStatementDenied) => return refused(TURNED_OFF),
        _ => {}
    }
    refused(match error {
        Error::SqliteFailure(_, Some(message)) => message,
        Error::SqlInputError { msg, .. } => msg,
        error => error.to_string(),
    })
}

pub fn refused(message: impl Into<String>) -> AppError {
    AppError::with_message(ErrorCode::QueryFailed, message)
}
