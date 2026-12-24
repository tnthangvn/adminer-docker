use ig_core::{AppError, ErrorCode, HostKey};
use ig_tunnel::Error;

pub fn app_error(error: Error) -> AppError {
    let code = match error {
        Error::HostUnknown(key) => return refused(ErrorCode::HostUnknown, key),
        Error::HostChanged(key) => return refused(ErrorCode::HostChanged, key),
        Error::Unreachable => ErrorCode::SshUnreachable,
        Error::LoginFailed => ErrorCode::SshLoginFailed,
        Error::PassphraseRequired => ErrorCode::PassphraseRequired,
        Error::PassphraseWrong => ErrorCode::PassphraseWrong,
        Error::KeyUnreadable => ErrorCode::KeyUnreadable,
        Error::HostNotOffered => ErrorCode::HostNotOffered,
        Error::KnownHostsUnavailable => ErrorCode::KnownHostsUnavailable,
        Error::TargetUnreachable => ErrorCode::Unreachable,
        Error::InvalidName => ErrorCode::RequestInvalid,
    };
    code.into()
}

fn refused(code: ErrorCode, key: ig_tunnel::HostKey) -> AppError {
    AppError::with_host_key(
        code,
        HostKey {
            host: key.host,
            port: key.port,
            algorithm: key.algorithm,
            fingerprint: key.fingerprint,
        },
    )
}
