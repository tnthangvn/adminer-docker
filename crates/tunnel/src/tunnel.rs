use std::collections::HashMap;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, Weak};
use std::task::{Context, Poll};
use std::time::Duration;

use russh::ChannelStream;
use russh::client::{self, Handle, Msg};
use russh::keys::{HashAlg, PublicKey, PublicKeyOrCertificate};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::auth;
use crate::config::Config;
use crate::known_hosts::{KnownHosts, Verdict};
use crate::route::{Hop, route};
use crate::{Error, HostKey, Local, Ssh, SshHost};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(30);
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(10);
const KEEPALIVE_MAX: usize = 3;
const SILENCE_LIMIT: Duration = Duration::from_secs(60);

type Offered = Arc<Mutex<HashMap<(String, u16), PublicKey>>>;
type Slot = tokio::sync::Mutex<Weak<Tunnel>>;

pub struct Tunnels {
    local: Local,
    known_hosts: KnownHosts,
    offered: Offered,
    slots: Mutex<HashMap<Ssh, Arc<Slot>>>,
}

pub struct Tunnel {
    hops: Vec<Handle<HostCheck>>,
}

pub struct TunnelStream {
    channel: ChannelStream<Msg>,
    _tunnel: Arc<Tunnel>,
}

struct HostCheck {
    host: String,
    port: u16,
    known_hosts: KnownHosts,
    offered: Offered,
}

impl Tunnels {
    pub fn new(local: Local) -> Self {
        Self {
            known_hosts: KnownHosts::new(&local.home),
            local,
            offered: Offered::default(),
            slots: Mutex::default(),
        }
    }

    pub fn hosts(&self) -> Vec<SshHost> {
        Config::read(&self.local.home).hosts()
    }

    pub fn trust_host(&self, host: &str, port: u16, fingerprint: &str) -> Result<(), Error> {
        let offered = self.offered.lock().unwrap();
        let key = offered
            .get(&(host.to_owned(), port))
            .filter(|key| key.fingerprint(HashAlg::Sha256).to_string() == fingerprint)
            .ok_or(Error::HostNotOffered)?;
        match self.known_hosts.check(host, port, key)? {
            Verdict::Known => Ok(()),
            Verdict::Unknown => self.known_hosts.add(host, port, key),
            Verdict::Changed => Err(Error::HostChanged(host_key(host, port, key))),
        }
    }

    pub async fn open(&self, ssh: &Ssh) -> Result<Arc<Tunnel>, Error> {
        let slot = self.slot(ssh);
        let mut current = slot.lock().await;
        if let Some(tunnel) = current.upgrade()
            && !tunnel.is_closed()
        {
            return Ok(tunnel);
        }
        let tunnel = Arc::new(self.dial(ssh).await?);
        *current = Arc::downgrade(&tunnel);
        Ok(tunnel)
    }

    fn slot(&self, ssh: &Ssh) -> Arc<Slot> {
        let mut slots = self.slots.lock().unwrap();
        slots.retain(|_, slot| {
            Arc::strong_count(slot) > 1
                || slot
                    .try_lock()
                    .is_ok_and(|tunnel| tunnel.strong_count() > 0)
        });
        slots.entry(ssh.clone()).or_default().clone()
    }

    async fn dial(&self, ssh: &Ssh) -> Result<Tunnel, Error> {
        let (local, ssh) = (self.local.clone(), ssh.clone());
        let route = tokio::task::spawn_blocking(move || route(&local, &ssh))
            .await
            .unwrap()?;
        let mut hops: Vec<Handle<HostCheck>> = Vec::new();
        for hop in &route {
            let mut handle = timeout(CONNECT_TIMEOUT, self.greet(hop, hops.last()))
                .await
                .map_err(|_| Error::Unreachable)??;
            let signing_in = auth::sign_in(&mut handle, &hop.user, &hop.sign_in);
            timeout(SIGN_IN_TIMEOUT, signing_in)
                .await
                .map_err(|_| Error::Unreachable)??;
            hops.push(handle);
        }
        Ok(Tunnel { hops })
    }

    async fn greet(
        &self,
        hop: &Hop,
        via: Option<&Handle<HostCheck>>,
    ) -> Result<Handle<HostCheck>, Error> {
        let mut config = client::Config::default();
        config.preferred = self.known_hosts.preferred(&hop.host, hop.port)?;
        config.keepalive_interval = Some(KEEPALIVE_INTERVAL);
        config.keepalive_max = KEEPALIVE_MAX;
        config.inactivity_timeout = Some(SILENCE_LIMIT);
        let config = Arc::new(config);
        let check = HostCheck {
            host: hop.host.clone(),
            port: hop.port,
            known_hosts: self.known_hosts.clone(),
            offered: self.offered.clone(),
        };
        match via {
            Some(previous) => {
                let channel = open_channel(previous, &hop.host, hop.port).await?;
                client::connect_stream(config, channel.into_stream(), check).await
            }
            None => {
                let socket = TcpStream::connect((hop.host.as_str(), hop.port))
                    .await
                    .map_err(|_| Error::Unreachable)?;
                socket.set_nodelay(true).map_err(|_| Error::Unreachable)?;
                client::connect_stream(config, socket, check).await
            }
        }
    }
}

impl Tunnel {
    pub async fn connect(self: &Arc<Self>, host: &str, port: u16) -> Result<TunnelStream, Error> {
        let last = self.hops.last().ok_or(Error::Unreachable)?;
        let channel = timeout(CONNECT_TIMEOUT, open_channel(last, host, port))
            .await
            .map_err(|_| Error::TargetUnreachable)?
            .map_err(|error| match error {
                russh::Error::ChannelOpenFailure(_) => Error::TargetUnreachable,
                _ => Error::Unreachable,
            })?;
        Ok(TunnelStream {
            channel: channel.into_stream(),
            _tunnel: self.clone(),
        })
    }

    fn is_closed(&self) -> bool {
        self.hops.iter().any(Handle::is_closed)
    }
}

async fn open_channel(
    handle: &Handle<HostCheck>,
    host: &str,
    port: u16,
) -> Result<russh::Channel<Msg>, russh::Error> {
    handle
        .channel_open_direct_tcpip(host, port.into(), "127.0.0.1", 0)
        .await
}

fn host_key(host: &str, port: u16, key: &PublicKey) -> HostKey {
    HostKey {
        host: host.to_owned(),
        port,
        algorithm: key.algorithm().to_string(),
        fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
    }
}

impl client::Handler for HostCheck {
    type Error = Error;

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, Error> {
        let key = key.public_key();
        let described = host_key(&self.host, self.port, &key);
        match self.known_hosts.check(&self.host, self.port, &key)? {
            Verdict::Known => Ok(true),
            Verdict::Changed => Err(Error::HostChanged(described)),
            Verdict::Unknown => {
                let address = (self.host.clone(), self.port);
                self.offered.lock().unwrap().insert(address, key);
                Err(Error::HostUnknown(described))
            }
        }
    }
}

impl AsyncRead for TunnelStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.channel).poll_read(context, buffer)
    }
}

impl AsyncWrite for TunnelStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.channel).poll_write(context, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.channel).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.channel).poll_shutdown(context)
    }
}
