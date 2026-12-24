use std::borrow::Cow;

use subtle::ConstantTimeEq;

pub type AssetLoader = fn(&str) -> Option<Cow<'static, [u8]>>;

pub struct ServerConfig {
    pub port: u16,
    pub token: String,
    pub assets: AssetLoader,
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

    pub(crate) fn session_cookie_name(&self) -> String {
        format!("ig_session_{}", self.port)
    }

    fn local_hosts(&self) -> [String; 2] {
        ["127.0.0.1", "localhost"].map(|name| format!("{name}:{}", self.port))
    }
}
