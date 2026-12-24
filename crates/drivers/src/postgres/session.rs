use std::{
    mem,
    ops::Deref,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use bytes::Bytes;
use ig_core::AppError;
use tokio::{pin, runtime::Handle, time::timeout};
use tokio_postgres::{Client, CopyInSink, Error, SimpleQueryMessage, error::SqlState};

use super::{
    errors::{describe, while_querying},
    link::Link,
    pool::lock,
};

const MAX_NOTICES: usize = 1000;
const CANCEL_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TransactionState {
    Closed,
    Open,
    Failed,
}

pub struct Session {
    link: Link,
    client: Option<Client>,
    notices: Arc<Mutex<Vec<String>>>,
    is_unusable: AtomicBool,
}

impl Session {
    pub async fn open(link: Link) -> Result<Self, AppError> {
        let notices: Arc<Mutex<Vec<String>>> = Arc::default();
        let received = notices.clone();
        let client = link
            .connect(move |notice| {
                let mut notices = lock(&received);
                if notices.len() < MAX_NOTICES {
                    notices.push(format!("{}: {}", notice.severity(), notice.message()));
                }
            })
            .await?;
        Ok(Self {
            link,
            client: Some(client),
            notices,
            is_unusable: AtomicBool::new(false),
        })
    }

    pub async fn use_schema(&self, schema: &str) -> Result<(), AppError> {
        let schema = schema.replace('"', "\"\"");
        self.run(&format!("SET search_path TO \"{schema}\"")).await
    }

    pub async fn run(&self, statement: &str) -> Result<(), AppError> {
        self.batch_execute(statement)
            .await
            .map_err(|error| while_querying(&error))
    }

    pub async fn is_in_transaction(&self) -> Result<bool, AppError> {
        Ok(self.transaction_state().await? != TransactionState::Closed)
    }

    pub async fn transaction_state(&self) -> Result<TransactionState, AppError> {
        let answer = self
            .simple_query("SELECT now() <> statement_timestamp()")
            .await;
        match answer {
            Ok(messages) => {
                let is_open = messages.iter().any(|message| {
                    matches!(message, SimpleQueryMessage::Row(row) if row.get(0) == Some("t"))
                });
                Ok(if is_open {
                    TransactionState::Open
                } else {
                    TransactionState::Closed
                })
            }
            Err(error) if error.code() == Some(&SqlState::IN_FAILED_SQL_TRANSACTION) => {
                Ok(TransactionState::Failed)
            }
            Err(error) => Err(while_querying(&error)),
        }
    }

    // tokio-postgres 0.7.19 sends a spare Sync after a refused COPY, which shifts later answers.
    pub async fn start_copy(&self, statement: &str) -> Result<Pin<Box<CopyInSink<Bytes>>>, Error> {
        let sink = self.copy_in(statement).await;
        if sink.is_err() {
            self.is_unusable.store(true, Ordering::Relaxed);
        }
        sink.map(Box::pin)
    }

    pub fn describe(&self, error: &Error) -> String {
        let message = describe(error);
        if self.is_unusable() {
            format!("{message}\nThe statements after this one were not run.")
        } else {
            message
        }
    }

    pub fn is_unusable(&self) -> bool {
        self.is_unusable.load(Ordering::Relaxed)
    }

    pub fn take_notices(&self) -> Vec<String> {
        mem::take(&mut lock(&self.notices))
    }

    pub fn close(mut self) {
        self.client = None;
    }
}

impl Deref for Session {
    type Target = Client;

    fn deref(&self) -> &Client {
        self.client.as_ref().expect("an open session has a client")
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let (Some(client), Ok(runtime)) = (self.client.take(), Handle::try_current()) else {
            return;
        };
        let link = self.link.clone();
        runtime.spawn(async move {
            let rolled_back = client.batch_execute("ROLLBACK");
            pin!(rolled_back);
            loop {
                link.cancel(client.cancel_token()).await;
                if timeout(CANCEL_INTERVAL, &mut rolled_back).await.is_ok() {
                    break;
                }
            }
        });
    }
}
