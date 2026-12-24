use ig_core::{AppError, ErrorCode};
use redis::{RedisError, ServerError};

pub fn while_signing_in(error: RedisError, has_password: bool) -> AppError {
    match reply(&error) {
        Some(_) if !has_password => ErrorCode::PasswordRequired.into(),
        Some(reply) => AppError::with_message(ErrorCode::LoginFailed, message(&reply)),
        None => broken_while_connecting(&error),
    }
}

pub fn while_selecting(error: RedisError) -> AppError {
    let Some(reply) = reply(&error) else {
        return broken_while_connecting(&error);
    };
    let message = message(&reply);
    let code = match reply.code() {
        "NOAUTH" => return ErrorCode::PasswordRequired.into(),
        "DENIED" => ErrorCode::Unreachable,
        "ERR" if message.contains("DB index") => ErrorCode::DatabaseNotFound,
        _ => ErrorCode::QueryFailed,
    };
    AppError::with_message(code, message)
}

pub fn while_running(error: RedisError) -> AppError {
    match reply(&error) {
        Some(reply) => refused(&reply),
        None if error.is_timeout() => ErrorCode::TimedOut.into(),
        None if error.is_io_error() => ErrorCode::ConnectionLost.into(),
        None => ErrorCode::Unexpected.into(),
    }
}

pub fn is_reply(error: &RedisError) -> bool {
    reply(error).is_some()
}

pub fn is_unknown_command(error: &RedisError) -> bool {
    reply(error).is_some_and(|reply| {
        let message = message(&reply).to_ascii_lowercase();
        message.starts_with("err unknown command")
    })
}

pub fn is_forbidden(error: &RedisError) -> bool {
    error.code() == Some("NOPERM")
}

pub fn message(reply: &ServerError) -> String {
    match reply.details() {
        Some(details) => format!("{} {details}", reply.code()),
        None => reply.code().to_owned(),
    }
}

fn refused(reply: &ServerError) -> AppError {
    let message = message(reply);
    match reply.code() {
        "WRONGTYPE" => ErrorCode::KeyWrongType.into(),
        _ if message == "ERR no such key" => ErrorCode::KeyNotFound.into(),
        _ => AppError::with_message(ErrorCode::QueryFailed, message),
    }
}

fn reply(error: &RedisError) -> Option<ServerError> {
    let replies = error.clone().into_server_errors()?;
    replies.first().map(|(_, reply)| reply.clone())
}

fn broken_while_connecting(error: &RedisError) -> AppError {
    if error.is_timeout() {
        ErrorCode::TimedOut.into()
    } else {
        ErrorCode::Unreachable.into()
    }
}
