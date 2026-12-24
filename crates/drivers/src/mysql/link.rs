use std::{
    collections::HashMap,
    io,
    net::Ipv4Addr,
    panic::AssertUnwindSafe,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use futures_util::FutureExt;
use ig_core::{AppError, ErrorCode};
use mysql_async::{Conn, OptsBuilder, SslOpts};
use tokio::{
    io::copy_bidirectional,
    net::{TcpListener, TcpStream},
    time::timeout,
};

use super::{errors, plugin};
use crate::{Dialer, Login, Stream, address::ServerAddress, common::Openings};

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const PROGRAM_NAME: &str = "adminer-instrument";
const KEEPALIVE: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct Link {
    options: OptsBuilder,
    username: String,
    has_password: bool,
    address: Arc<ServerAddress>,
    dialer: Option<Arc<dyn Dialer>>,
    skips_tls: Arc<AtomicBool>,
    openings: Openings,
}

impl Link {
    pub fn new(address: ServerAddress, login: Login, dialer: Option<Arc<dyn Dialer>>) -> Self {
        let has_password = !login.password.is_empty();
        let program = ("program_name".to_owned(), PROGRAM_NAME.to_owned());
        let options = OptsBuilder::default()
            .ip_or_hostname(&address.host)
            .tcp_port(address.port)
            .user(Some(&login.username))
            .pass(has_password.then_some(login.password))
            .prefer_socket(false)
            .tcp_keepalive(Some(KEEPALIVE))
            .client_found_rows(true)
            .connect_attributes(HashMap::from([program]));
        Self {
            options,
            username: login.username,
            has_password,
            address: Arc::new(address),
            dialer,
            skips_tls: Arc::default(),
            openings: Openings::default(),
        }
    }

    pub async fn settled(&self) {
        self.openings.settled().await;
    }

    pub fn for_database(&self, database: Option<&str>) -> Self {
        let mut link = self.clone();
        link.options = link.options.db_name(database);
        link
    }

    pub async fn connect(&self) -> Result<Conn, AppError> {
        let _opening = self.openings.start();
        let result = match self.sign_in().await? {
            Err(error)
                if self.has_password
                    && errors::denies_access(&error)
                    && self.uses_ed25519().await =>
            {
                self.sign_in().await?
            }
            result => result,
        };
        result.map_err(|error| errors::while_connecting(&error, self.has_password))
    }

    async fn uses_ed25519(&self) -> bool {
        let work = async {
            let (host, port) = (&self.address.host, self.address.port);
            let stream = match &self.dialer {
                Some(dialer) => dialer.dial(host, port).await.ok()?,
                None => Stream::new(TcpStream::connect((host.as_str(), port)).await.ok()?),
            };
            plugin::uses_ed25519(stream, &self.username).await.ok()
        };
        timeout(CONNECT_TIMEOUT, work).await == Ok(Some(true))
    }

    async fn sign_in(&self) -> Result<Result<Conn, mysql_async::Error>, AppError> {
        if !self.skips_tls.load(Ordering::Relaxed) {
            let tls = SslOpts::default()
                .with_danger_accept_invalid_certs(true)
                .with_danger_tls_hostname_override(Some(self.address.host.clone()));
            match self.attempt(self.options.clone().ssl_opts(tls)).await? {
                Err(error) if errors::refuses_tls(&error) => {
                    self.skips_tls.store(true, Ordering::Relaxed);
                }
                result => return Ok(result),
            }
        }
        self.attempt(self.options.clone()).await
    }

    async fn attempt(
        &self,
        options: OptsBuilder,
    ) -> Result<Result<Conn, mysql_async::Error>, AppError> {
        let options = match &self.dialer {
            Some(dialer) => {
                let stream = dialer.dial(&self.address.host, self.address.port).await?;
                let port = forward_once(stream)
                    .await
                    .map_err(|_| ErrorCode::Unexpected)?;
                options
                    .ip_or_hostname(Ipv4Addr::LOCALHOST.to_string())
                    .tcp_port(port)
            }
            None => options,
        };
        let opening = AssertUnwindSafe(Conn::new(options)).catch_unwind();
        timeout(CONNECT_TIMEOUT, opening)
            .await
            .map_err(|_| ErrorCode::TimedOut)?
            .map_err(|_| ErrorCode::SignInNotSupported.into())
    }
}

async fn forward_once(mut stream: Stream) -> io::Result<u16> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let port = listener.local_addr()?.port();
    tokio::spawn(async move {
        let accepted = timeout(CONNECT_TIMEOUT, listener.accept()).await;
        drop(listener);
        if let Ok(Ok((mut socket, _))) = accepted {
            let _ = socket.set_nodelay(true);
            let _ = copy_bidirectional(&mut socket, &mut stream).await;
        }
    });
    Ok(port)
}
