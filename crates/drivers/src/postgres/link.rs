use std::{future::poll_fn, sync::Arc};

use ig_core::{AppError, ErrorCode};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    time::timeout,
};
use tokio_postgres::{
    AsyncMessage, CancelToken, Client, Config, Connection, Error, error::DbError,
    tls::MakeTlsConnect,
};
use tokio_postgres_rustls::MakeRustlsConnect;

use super::{errors, pool::CONNECT_TIMEOUT, tls};
use crate::{Dialer, Stream, common::Openings};

type Tls = <MakeRustlsConnect as MakeTlsConnect<Stream>>::TlsConnect;

#[derive(Clone)]
pub struct Link {
    config: Config,
    via: Option<Via>,
    openings: Openings,
}

#[derive(Clone)]
pub struct Via {
    pub dialer: Arc<dyn Dialer>,
    pub host: String,
    pub port: u16,
}

impl Link {
    pub fn new(config: Config, via: Option<Via>) -> Self {
        Self {
            config,
            via,
            openings: Openings::default(),
        }
    }

    pub async fn settled(&self) {
        self.openings.settled().await;
    }

    pub fn for_database(&self, database: &str) -> Self {
        let mut link = self.clone();
        link.config.dbname(database);
        link
    }

    pub fn database(&self) -> &str {
        self.config.get_dbname().unwrap_or_default()
    }

    pub async fn connect(
        &self,
        on_notice: impl Fn(&DbError) + Send + 'static,
    ) -> Result<Client, AppError> {
        let _opening = self.openings.start();
        let Some(via) = &self.via else {
            return within_limit(self.config.connect(tls::connector()))
                .await
                .map(|(client, connection)| listen(client, connection, on_notice));
        };
        let stream = via.dial().await?;
        within_limit(self.config.connect_raw(stream, via.tls()))
            .await
            .map(|(client, connection)| listen(client, connection, on_notice))
    }

    pub async fn cancel(&self, running: CancelToken) {
        let Some(via) = &self.via else {
            let _ = timeout(CONNECT_TIMEOUT, running.cancel_query(tls::connector())).await;
            return;
        };
        if let Ok(stream) = via.dial().await {
            let cancelling = running.cancel_query_raw(stream, via.tls());
            let _ = timeout(CONNECT_TIMEOUT, cancelling).await;
        }
    }
}

impl Via {
    async fn dial(&self) -> Result<Stream, AppError> {
        self.dialer.dial(&self.host, self.port).await
    }

    fn tls(&self) -> Tls {
        let Ok(tls) = MakeTlsConnect::<Stream>::make_tls_connect(&mut tls::connector(), &self.host);
        tls
    }
}

async fn within_limit<T>(
    connecting: impl Future<Output = Result<T, Error>>,
) -> Result<T, AppError> {
    timeout(CONNECT_TIMEOUT, connecting)
        .await
        .map_err(|_| ErrorCode::TimedOut)?
        .map_err(|error| errors::while_connecting(&error))
}

fn listen<S, T>(
    client: Client,
    mut connection: Connection<S, T>,
    on_notice: impl Fn(&DbError) + Send + 'static,
) -> Client
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    T: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        while let Some(Ok(message)) = poll_fn(|cx| connection.poll_message(cx)).await {
            if let AsyncMessage::Notice(notice) = message {
                on_notice(&notice);
            }
        }
    });
    client
}
