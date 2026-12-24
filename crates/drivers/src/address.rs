use std::{fmt, net::Ipv6Addr};

use ig_core::{AppError, ErrorCode};

const DEFAULT_HOST: &str = "localhost";

#[derive(Debug, PartialEq, Eq)]
pub struct ServerAddress {
    pub host: String,
    pub port: u16,
}

impl ServerAddress {
    pub fn parse(input: &str, default_port: u16) -> Result<Self, AppError> {
        let input = input.trim();
        let (host, port) = if input.parse::<Ipv6Addr>().is_ok() {
            (input, None)
        } else if let Some(rest) = input.strip_prefix('[') {
            let (host, port) = rest.split_once(']').ok_or(ErrorCode::RequestInvalid)?;
            host.parse::<Ipv6Addr>()
                .map_err(|_| ErrorCode::RequestInvalid)?;
            let port = match port {
                "" => None,
                port => Some(port.strip_prefix(':').ok_or(ErrorCode::RequestInvalid)?),
            };
            (host, port)
        } else {
            let (host, port) = match input.split_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (input, None),
            };
            let is_allowed = |c: char| c.is_alphanumeric() || matches!(c, '.' | '-' | '_');
            if !host.chars().all(is_allowed) {
                return Err(ErrorCode::RequestInvalid.into());
            }
            (host, port)
        };
        Ok(Self {
            host: if host.is_empty() { DEFAULT_HOST } else { host }.to_owned(),
            port: port.map_or(Ok(default_port), parse_port)?,
        })
    }
}

fn parse_port(port: &str) -> Result<u16, AppError> {
    match port.parse() {
        Ok(port) if port > 0 => Ok(port),
        _ => Err(ErrorCode::RequestInvalid.into()),
    }
}

impl fmt::Display for ServerAddress {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.host.contains(':') {
            write!(formatter, "[{}]:{}", self.host, self.port)
        } else {
            write!(formatter, "{}:{}", self.host, self.port)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_host_and_port() {
        let cases = [
            ("", "localhost:5432"),
            ("  ", "localhost:5432"),
            ("db", "db:5432"),
            (" db.example.com:6000 ", "db.example.com:6000"),
            ("my_db-1:5433", "my_db-1:5433"),
            (":5433", "localhost:5433"),
            ("10.0.0.5:5433", "10.0.0.5:5433"),
            ("::1", "[::1]:5432"),
            ("[::1]", "[::1]:5432"),
            ("[::1]:5433", "[::1]:5433"),
        ];

        for (input, expected) in cases {
            let address = ServerAddress::parse(input, 5432).unwrap();
            assert_eq!(address.to_string(), expected, "{input:?}");
        }
    }

    #[test]
    fn rejects_anything_else() {
        let inputs = [
            "db:",
            "db:0",
            "db:65536",
            "db:abc",
            "db:5432:5432",
            "[::1",
            "[::1]5432",
            "[db]:5432",
            "/var/run/postgresql",
            "postgres://user@db/app",
            "db name",
            "a,b",
        ];

        for input in inputs {
            let error = ServerAddress::parse(input, 5432).unwrap_err();
            assert_eq!(error.code, ErrorCode::RequestInvalid, "{input:?}");
        }
    }
}
