use std::sync::Arc;

use async_trait::async_trait;
use ig_core::{AppError, ErrorCode};
use ig_drivers::{Dialer, Stream};
use ig_store::{Secret, SshSignIn};
use ig_tunnel::{Error, Ssh, TunnelStream, Tunnels};

use crate::containers::ssh::errors::app_error;

pub struct SshDialer {
    tunnels: Arc<Tunnels>,
    ssh: Ssh,
}

impl SshDialer {
    pub fn new(tunnels: Arc<Tunnels>, ssh: &ig_store::Ssh) -> Result<Self, ErrorCode> {
        let expose = |secret: &Secret| secret.expose().to_owned();
        let sign_in = match &ssh.sign_in {
            SshSignIn::Config => ig_tunnel::SshSignIn::Config,
            SshSignIn::Key { path, passphrase } => ig_tunnel::SshSignIn::Key {
                path: path.clone(),
                passphrase: passphrase.as_ref().map(expose),
            },
            SshSignIn::Password { password } => ig_tunnel::SshSignIn::Password {
                password: password
                    .as_ref()
                    .map(expose)
                    .ok_or(ErrorCode::PasswordRequired)?,
            },
        };
        Ok(Self {
            tunnels,
            ssh: Ssh {
                host: ssh.host.clone(),
                user: ssh.user.clone(),
                port: ssh.port,
                sign_in,
            },
        })
    }
}

impl SshDialer {
    async fn connect(&self, host: &str, port: u16) -> Result<TunnelStream, Error> {
        let tunnel = self.tunnels.open(&self.ssh).await?;
        tunnel.connect(host, port).await
    }
}

#[async_trait]
impl Dialer for SshDialer {
    async fn dial(&self, host: &str, port: u16) -> Result<Stream, AppError> {
        let stream = match self.connect(host, port).await {
            Err(Error::Unreachable) => self.connect(host, port).await,
            result => result,
        };
        stream.map(Stream::new).map_err(app_error)
    }
}
