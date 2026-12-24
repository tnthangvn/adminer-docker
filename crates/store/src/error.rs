use std::{fmt, io};

#[derive(Debug)]
pub enum StoreError {
    NotFound,
    Unreadable,
    Readable,
    Io(io::Error),
}

impl From<io::Error> for StoreError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => formatter.write_str("profile not found"),
            Self::Unreadable => formatter.write_str("saved profiles cannot be decrypted"),
            Self::Readable => formatter.write_str("saved profiles can be decrypted"),
            Self::Io(error) => write!(formatter, "profile storage failed: {error}"),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::NotFound | Self::Unreadable | Self::Readable => None,
        }
    }
}
