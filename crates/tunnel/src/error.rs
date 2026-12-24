use std::fmt;

use crate::HostKey;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Unreachable,
    LoginFailed,
    PassphraseRequired,
    PassphraseWrong,
    KeyUnreadable,
    HostUnknown(HostKey),
    HostChanged(HostKey),
    HostNotOffered,
    KnownHostsUnavailable,
    TargetUnreachable,
    InvalidName,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Unreachable => "the SSH server cannot be reached",
            Self::LoginFailed => "the SSH server refused the login",
            Self::PassphraseRequired => "the private key needs its passphrase",
            Self::PassphraseWrong => "the passphrase does not open the private key",
            Self::KeyUnreadable => "the private key cannot be read",
            Self::HostUnknown(_) => "the SSH host key is not known yet",
            Self::HostChanged(_) => "the SSH host key is not the one on record",
            Self::HostNotOffered => "that SSH host key was not offered",
            Self::KnownHostsUnavailable => "known_hosts cannot be read or written",
            Self::TargetUnreachable => "the SSH server cannot reach the address",
            Self::InvalidName => "the host or user name cannot be given to ProxyCommand",
        })
    }
}

impl std::error::Error for Error {}

impl From<russh::Error> for Error {
    fn from(_: russh::Error) -> Self {
        Self::Unreachable
    }
}

impl From<russh::SendError> for Error {
    fn from(_: russh::SendError) -> Self {
        Self::Unreachable
    }
}
