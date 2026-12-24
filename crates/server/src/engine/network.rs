use std::{
    fmt,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    path::PathBuf,
};

use ring::hmac;

use super::{
    attempts::{Attempts, Refusal},
    sessions::Sessions,
};

const SHORTEST_PASSWORD: usize = 12;

pub struct AccessPassword {
    key: hmac::Key,
    tag: hmac::Tag,
}

#[derive(Debug)]
pub enum PasswordError {
    TooShort,
    NoRandomness,
}

impl fmt::Display for PasswordError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort => write!(
                formatter,
                "the access password must have at least {SHORTEST_PASSWORD} characters"
            ),
            Self::NoRandomness => write!(formatter, "the system has no random numbers to give"),
        }
    }
}

impl std::error::Error for PasswordError {}

impl AccessPassword {
    pub fn new(password: &str) -> Result<Self, PasswordError> {
        if password.trim().chars().count() < SHORTEST_PASSWORD {
            return Err(PasswordError::TooShort);
        }
        let mut secret = [0u8; 32];
        getrandom::fill(&mut secret).map_err(|_| PasswordError::NoRandomness)?;
        let key = hmac::Key::new(hmac::HMAC_SHA256, &secret);
        let tag = hmac::sign(&key, password.as_bytes());
        Ok(Self { key, tag })
    }

    fn matches(&self, candidate: &str) -> bool {
        hmac::verify(&self.key, candidate.as_bytes(), self.tag.as_ref()).is_ok()
    }
}

pub struct NetworkAccess {
    listen: IpAddr,
    host_names: Vec<String>,
    password: AccessPassword,
    attempts: Attempts,
    sessions: Sessions,
    pub(crate) sqlite_folders: Vec<PathBuf>,
}

#[derive(Debug)]
pub enum LoginError {
    Refused(Refusal),
    NoRandomness,
}

impl NetworkAccess {
    pub fn new(listen: IpAddr, host_names: Vec<String>, password: AccessPassword) -> Self {
        Self {
            listen: listen.to_canonical(),
            host_names,
            password,
            attempts: Attempts::default(),
            sessions: Sessions::default(),
            sqlite_folders: Vec::new(),
        }
    }

    pub fn with_sqlite_folders(self, sqlite_folders: Vec<PathBuf>) -> Self {
        Self {
            sqlite_folders,
            ..self
        }
    }

    pub(crate) fn log_in(&self, peer: IpAddr, password: &str) -> Result<String, LoginError> {
        self.attempts
            .check(peer, || self.password.matches(password))
            .map_err(LoginError::Refused)?;
        self.sessions.open().map_err(|_| LoginError::NoRandomness)
    }

    pub(crate) fn has_session(&self, token: &str) -> bool {
        self.sessions.use_token(token)
    }

    pub(crate) fn log_out(&self, token: &str) {
        self.sessions.close(token);
    }

    pub(crate) fn accepts_host(&self, host: &str, port: u16) -> bool {
        Host::parse(host).is_some_and(|host| {
            self.has_name(host.name) || (is_address(host.name) && host.port == Some(port))
        })
    }

    pub(crate) fn accepts_origin(&self, origin: &str, host: &str) -> bool {
        let Some((scheme, origin_host)) = origin.split_once("://") else {
            return false;
        };
        let is_behind_proxy = Host::parse(host).is_some_and(|host| self.has_name(host.name));
        let is_known_scheme = scheme == "http" || (scheme == "https" && is_behind_proxy);
        is_known_scheme && origin_host.eq_ignore_ascii_case(host)
    }

    pub(crate) fn is_this_machine(&self, peer: IpAddr, host: &str) -> bool {
        let is_own = |address: IpAddr| address.is_loopback() || address == self.listen;
        let is_own_host = Host::parse(host).is_some_and(|host| {
            !self.has_name(host.name)
                && (host.name == "localhost" || address_of(host.name).is_some_and(is_own))
        });
        is_own(peer.to_canonical()) && is_own_host
    }

    fn has_name(&self, name: &str) -> bool {
        self.host_names
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(name))
    }
}

struct Host<'a> {
    name: &'a str,
    port: Option<u16>,
}

impl<'a> Host<'a> {
    fn parse(host: &'a str) -> Option<Self> {
        let name_length = match host.strip_prefix('[') {
            Some(rest) => rest.find(']')? + 2,
            None => host.find(':').unwrap_or(host.len()),
        };
        let (name, rest) = host.split_at(name_length);
        let port = match rest.strip_prefix(':') {
            Some(digits) if digits.bytes().all(|byte| byte.is_ascii_digit()) => {
                Some(digits.parse().ok()?)
            }
            None if rest.is_empty() => None,
            _ => return None,
        };
        Some(Self { name, port })
    }
}

fn is_address(name: &str) -> bool {
    name == "localhost" || address_of(name).is_some_and(|address| !address.is_unspecified())
}

fn address_of(name: &str) -> Option<IpAddr> {
    match name.strip_prefix('[') {
        Some(rest) => rest
            .strip_suffix(']')?
            .parse::<Ipv6Addr>()
            .ok()
            .map(IpAddr::from),
        None => name.parse::<Ipv4Addr>().ok().map(IpAddr::from),
    }
}
