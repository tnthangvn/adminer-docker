use std::borrow::Cow;

use ig_store::Store;
use ig_tunnel::Local;
use subtle::ConstantTimeEq;

use super::launch_code::LaunchCode;

pub type AssetLoader = fn(&str) -> Option<Cow<'static, [u8]>>;

pub struct ServerConfig {
    pub port: u16,
    pub token: String,
    pub launch_code: Option<LaunchCode>,
    pub assets: AssetLoader,
    pub store: Store,
    pub ssh: Local,
}

impl ServerConfig {
    pub(crate) fn accepts_token(&self, candidate: &str) -> bool {
        self.token.as_bytes().ct_eq(candidate.as_bytes()).into()
    }

    pub(crate) fn accepts_host(&self, host: &str) -> bool {
        self.local_hosts().iter().any(|allowed| allowed == host)
    }

    pub(crate) fn accepts_origin(&self, origin: &str) -> bool {
        origin
            .strip_prefix("http://")
            .is_some_and(|host| self.accepts_host(host))
    }

    fn local_hosts(&self) -> [String; 2] {
        ["127.0.0.1", "localhost"].map(|name| format!("{name}:{}", self.port))
    }
}
