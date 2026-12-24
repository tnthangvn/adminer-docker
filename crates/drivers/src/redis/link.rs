use std::{sync::Arc, time::Duration};

use ig_core::{AppError, ErrorCode, KeyError};
use redis::{
    AsyncConnectionConfig, Cmd, FromRedisValue, Pipeline, ProtocolVersion, RedisConnectionInfo,
    RedisError, aio::MultiplexedConnection, cmd,
};
use rustls::pki_types::ServerName;
use tokio::{net::TcpStream, task::JoinHandle, time::timeout};
use tokio_rustls::TlsConnector;

use super::errors;
use crate::{Dialer, Stream, tls};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);

pub struct Link {
    pub host: String,
    pub port: u16,
    pub tls: bool,
    pub username: String,
    pub password: String,
    pub dialer: Option<Arc<dyn Dialer>>,
}

pub struct Live {
    connection: MultiplexedConnection,
    driver: JoinHandle<()>,
}

impl Link {
    pub async fn connect(&self, database: u32) -> Result<Live, AppError> {
        timeout(CONNECT_TIMEOUT, async {
            let live = Live::start(self.stream().await?).await?;
            self.sign_in(&live).await?;
            select(&live, database).await?;
            Ok(live)
        })
        .await
        .map_err(|_| ErrorCode::TimedOut)?
    }

    async fn stream(&self) -> Result<Stream, AppError> {
        let stream = match &self.dialer {
            Some(dialer) => dialer.dial(&self.host, self.port).await?,
            None => {
                let socket = TcpStream::connect((self.host.as_str(), self.port))
                    .await
                    .map_err(|_| ErrorCode::Unreachable)?;
                socket
                    .set_nodelay(true)
                    .map_err(|_| ErrorCode::Unreachable)?;
                Stream::new(socket)
            }
        };
        if !self.tls {
            return Ok(stream);
        }
        let name =
            ServerName::try_from(self.host.clone()).map_err(|_| ErrorCode::RequestInvalid)?;
        let stream = TlsConnector::from(Arc::new(tls::client_config()))
            .connect(name, stream)
            .await
            .map_err(|_| ErrorCode::Unreachable)?;
        Ok(Stream::new(stream))
    }

    async fn sign_in(&self, live: &Live) -> Result<(), AppError> {
        if self.username.is_empty() && self.password.is_empty() {
            return Ok(());
        }
        let mut auth = cmd("AUTH");
        if !self.username.is_empty() {
            auth.arg(&self.username);
        }
        auth.arg(&self.password);
        live.send(&auth)
            .await
            .map_err(|error| errors::while_signing_in(error, !self.password.is_empty()))
    }
}

async fn select(live: &Live, database: u32) -> Result<(), AppError> {
    match live.send(cmd("SELECT").arg(database)).await {
        Err(error) if database == 0 && errors::is_forbidden(&error) => Ok(()),
        result => result.map_err(errors::while_selecting),
    }
}

impl Live {
    async fn start(stream: Stream) -> Result<Self, AppError> {
        let info = RedisConnectionInfo::default()
            .set_protocol(ProtocolVersion::RESP2)
            .set_skip_set_lib_name();
        let config = AsyncConnectionConfig::new().set_response_timeout(Some(RESPONSE_TIMEOUT));
        let (connection, driver) = MultiplexedConnection::new_with_config(&info, stream, config)
            .await
            .map_err(|_| ErrorCode::Unreachable)?;
        Ok(Self {
            connection,
            driver: tokio::spawn(driver),
        })
    }

    pub fn is_closed(&self) -> bool {
        self.driver.is_finished()
    }

    pub async fn ask<T: FromRedisValue>(&self, command: &Cmd) -> Result<T, KeyError> {
        self.send(command).await.map_err(errors::while_running)
    }

    pub async fn ask_all<T: FromRedisValue>(&self, commands: &Pipeline) -> Result<T, KeyError> {
        let result = commands.query_async(&mut self.connection.clone()).await;
        self.close_if_stuck(result).map_err(errors::while_running)
    }

    async fn send<T: FromRedisValue>(&self, command: &Cmd) -> Result<T, RedisError> {
        let result = command.query_async(&mut self.connection.clone()).await;
        self.close_if_stuck(result)
    }

    fn close_if_stuck<T>(&self, result: Result<T, RedisError>) -> Result<T, RedisError> {
        if result.as_ref().is_err_and(RedisError::is_timeout) {
            self.driver.abort();
        }
        result
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.driver.abort();
    }
}
