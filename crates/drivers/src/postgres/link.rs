use std::{
    future::poll_fn,
    sync::{Arc, Mutex},
};

use ig_core::{AppError, ErrorCode};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::watch,
    time::timeout,
};
use tokio_postgres::{
    AsyncMessage, CancelToken, Client, Config, Connection, Error, error::Severity,
    tls::MakeTlsConnect,
};
use tokio_postgres_rustls::MakeRustlsConnect;

use super::{
    errors,
    pool::{CONNECT_TIMEOUT, lock},
    tls,
};
use crate::{Dialer, Stream};

type Warning = Arc<Mutex<Option<String>>>;
type Tls = <MakeRustlsConnect as MakeTlsConnect<Stream>>::TlsConnect;

#[derive(Clone)]
pub struct Link {
    config: Config,
    via: Option<Via>,
    opening: watch::Sender<usize>,
}

struct Opening<'a>(&'a watch::Sender<usize>);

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
            opening: watch::Sender::new(0),
        }
    }

    pub async fn settled(&self) {
        let _ = self.opening.subscribe().wait_for(|count| *count == 0).await;
    }

    pub fn for_database(&self, database: &str) -> Self {
        let mut link = self.clone();
        link.config.dbname(database);
        link
    }

    pub async fn connect(&self, warning: &Warning) -> Result<Client, AppError> {
        let _opening = Opening::start(&self.opening);
        let Some(via) = &self.via else {
            return within_limit(self.config.connect(tls::connector()))
                .await
                .map(|(client, connection)| listen(client, connection, warning));
        };
        let stream = via.dial().await?;
        within_limit(self.config.connect_raw(stream, via.tls()))
            .await
            .map(|(client, connection)| listen(client, connection, warning))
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

impl<'a> Opening<'a> {
    fn start(count: &'a watch::Sender<usize>) -> Self {
        count.send_modify(|count| *count += 1);
        Self(count)
    }
}

impl Drop for Opening<'_> {
    fn drop(&mut self) {
        self.0.send_modify(|count| *count -= 1);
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

fn listen<S, T>(client: Client, mut connection: Connection<S, T>, warning: &Warning) -> Client
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    T: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let warning = Arc::clone(warning);
    tokio::spawn(async move {
        while let Some(Ok(message)) = poll_fn(|cx| connection.poll_message(cx)).await {
            if let AsyncMessage::Notice(notice) = message
                && notice.parsed_severity() == Some(Severity::Warning)
            {
                *lock(&warning) = Some(notice.message().to_owned());
            }
        }
    });
    client
}
