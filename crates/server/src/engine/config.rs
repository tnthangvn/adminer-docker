use std::{borrow::Cow, net::IpAddr};

use ig_store::Store;
use ig_tunnel::Local;
use subtle::ConstantTimeEq;

use super::{launch_code::LaunchCode, network::NetworkAccess};

pub type AssetLoader = fn(&str) -> Option<Cow<'static, [u8]>>;

pub struct ServerConfig {
    pub port: u16,
    pub token: String,
    pub launch_code: Option<LaunchCode>,
    pub network: Option<NetworkAccess>,
    pub assets: AssetLoader,
    pub store: Store,
    pub ssh: Local,
}

impl ServerConfig {
    pub(crate) fn accepts_token(&self, candidate: &str) -> bool {
        self.token.as_bytes().ct_eq(candidate.as_bytes()).into()
    }

    pub(crate) fn accepts_host(&self, host: &str) -> bool {
        match &self.network {
            Some(network) => network.accepts_host(host, self.port),
            None => self.is_local_host(host),
        }
    }

    pub(crate) fn accepts_origin(&self, origin: &str, host: &str) -> bool {
        match &self.network {
            Some(network) => network.accepts_origin(origin, host),
            None => origin
                .strip_prefix("http://")
                .is_some_and(|origin_host| self.is_local_host(origin_host)),
        }
    }

    pub(crate) fn accepts_link(&self, peer: Option<IpAddr>, host: &str) -> bool {
        match &self.network {
            Some(network) => peer.is_some_and(|peer| network.is_this_machine(peer, host)),
            None => true,
        }
    }

    fn is_local_host(&self, host: &str) -> bool {
        ["127.0.0.1", "localhost"]
            .iter()
            .any(|name| format!("{name}:{}", self.port) == host)
    }
}
