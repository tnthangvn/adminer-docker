use std::ops::{Deref, DerefMut};

use ig_core::{AppError, ErrorCode};
use mysql_async::{Error, consts::StatusFlags};

use super::{
    SCHEMA,
    errors::{NOT_UNDONE, not_undone, while_querying},
    link::Link,
    pool::{Connection, abandon},
    split::{Control, Statement},
};

const EMPTY_QUERY: u16 = 1065;
const LOCK_WAIT_TIMEOUT: u16 = 1205;
const DEADLOCK: u16 = 1213;
const BEGIN: &str = "START TRANSACTION";
const ROLLBACK_IN_SCRIPT: &str = "ROLLBACK stops the script here, because everything runs in \
    one transaction.";

pub struct Session {
    pub link: Link,
    pub has_escapes: bool,
    connection: Option<Connection>,
}

impl Session {
    pub async fn open(link: Link, schema: Option<&str>) -> Result<Self, AppError> {
        schema.map_or(Ok(()), require_schema)?;
        let connection = Connection::open_as_configured(&link).await?;
        Ok(Self::new(link, connection))
    }

    pub async fn open_guarded(link: Link, schema: &str) -> Result<Self, AppError> {
        require_schema(schema)?;
        let connection = Connection::open(&link).await?;
        Ok(Self::new(link, connection))
    }

    fn new(link: Link, connection: Connection) -> Self {
        let mut session = Self {
            link,
            has_escapes: true,
            connection: Some(connection),
        };
        session.follow_escapes();
        session
    }

    pub async fn close(mut self) {
        if let Some(connection) = self.connection.take() {
            connection.close().await;
        }
    }

    pub async fn begin(&mut self) -> Result<(), AppError> {
        self.run(BEGIN).await
    }

    pub async fn is_in_transaction(&mut self) -> Result<bool, AppError> {
        self.run("DO 0").await?;
        Ok(self.has_status(StatusFlags::SERVER_STATUS_IN_TRANS) == Some(true))
    }

    pub async fn undo_after(&mut self, error: AppError) -> AppError {
        match self.undo().await {
            Ok(true) => not_undone(error),
            _ => error,
        }
    }

    pub fn follow_escapes(&mut self) {
        if let Some(is_off) = self.has_status(StatusFlags::SERVER_STATUS_NO_BACKSLASH_ESCAPES) {
            self.has_escapes = !is_off;
        }
    }

    fn has_left_transaction(&self) -> bool {
        self.has_status(StatusFlags::SERVER_STATUS_IN_TRANS) == Some(false)
    }

    fn has_status(&self, flag: StatusFlags) -> Option<bool> {
        let packet = self.conn.last_ok_packet();
        packet.map(|packet| packet.status_flags().contains(flag))
    }

    pub fn too_long(&self, statement: &str) -> Option<String> {
        let limit = self.max_statement;
        (statement.len() > limit).then(|| {
            format!(
                "The statement has {} bytes, more than max_allowed_packet of the server allows \
                ({limit}).",
                statement.len()
            )
        })
    }

    pub async fn attempt(&mut self, statement: &str) -> Result<Result<(), Failure>, AppError> {
        if let Some(message) = self.too_long(statement) {
            return Ok(Err(message.into()));
        }
        let outcome = self.try_run(statement).await;
        self.follow_escapes();
        match outcome {
            Err(error) if !is_empty_query(&error) => Failure::new(&error).map(Err),
            _ => Ok(Ok(())),
        }
    }
}

pub struct Failure {
    pub message: String,
    may_have_undone: bool,
}

impl Failure {
    pub fn new(error: &Error) -> Result<Self, AppError> {
        let failure = while_querying(error);
        if failure.code == ErrorCode::ConnectionLost {
            return Err(failure);
        }
        Ok(Self {
            message: failure.message.unwrap_or_else(|| error.to_string()),
            may_have_undone: matches!(
                error,
                Error::Server(error) if matches!(error.code, DEADLOCK | LOCK_WAIT_TIMEOUT)
            ),
        })
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self {
            message,
            may_have_undone: false,
        }
    }
}

pub struct Transaction {
    is_on: bool,
    count: u64,
    saved_until: u64,
    pending: u64,
    saved: u64,
}

impl Transaction {
    pub async fn start(session: &mut Session, is_on: bool) -> Result<Self, AppError> {
        if is_on {
            session.begin().await?;
        }
        Ok(Self {
            is_on,
            count: 0,
            saved_until: 0,
            pending: 0,
            saved: 0,
        })
    }

    pub fn admits(&mut self, statement: &Statement) -> Result<bool, Failure> {
        self.count += 1;
        match statement.control() {
            Some(Control::Begin | Control::Commit) if self.is_on => Ok(false),
            Some(Control::Rollback) if self.is_on => Err(ROLLBACK_IN_SCRIPT.to_owned().into()),
            _ => Ok(true),
        }
    }

    pub async fn after_success(
        &mut self,
        session: &mut Session,
        statement: &Statement,
    ) -> Result<(), AppError> {
        self.pending += 1;
        if !self.is_on {
            match statement.control() {
                Some(Control::Begin) => {
                    self.saved += self.pending - 1;
                    self.pending = 1;
                }
                Some(Control::Commit) => self.save_pending(),
                Some(Control::Rollback) => self.pending = 0,
                None => {}
            }
        }
        if session.has_left_transaction() {
            self.save_pending();
            if self.is_on {
                self.saved_until = self.count;
                session.begin().await?;
            }
        }
        Ok(())
    }

    pub async fn after_failure(
        &mut self,
        session: &mut Session,
        failure: &Failure,
    ) -> Result<Option<String>, AppError> {
        let mut has_kept = self.is_on && session.has_kept_changes().await?;
        if self.pending > 0 && !session.is_in_transaction().await? {
            if failure.may_have_undone {
                self.pending = 0;
            } else {
                self.save_pending();
                self.saved_until = self.count - 1;
            }
        }
        if self.is_on {
            has_kept |= session.undo().await?;
        }
        let kept = has_kept.then(|| NOT_UNDONE.to_owned());
        let lines: Vec<_> = self.saved_part().into_iter().chain(kept).collect();
        Ok((!lines.is_empty()).then(|| lines.join("\n")))
    }

    fn save_pending(&mut self) {
        self.saved += self.pending;
        self.pending = 0;
    }

    pub fn saved_count(&self) -> u64 {
        self.saved
    }

    pub fn saved_part(&self) -> Option<String> {
        (self.is_on && self.saved_until > 0).then(|| {
            format!(
                "Statements 1 to {} are saved and were not undone: a statement that changes a \
                structure ends the transaction in this database.",
                self.saved_until
            )
        })
    }

    pub async fn commit(&self, session: &mut Session) -> Result<Result<(), Failure>, AppError> {
        if self.is_on {
            session.attempt("COMMIT").await
        } else {
            Ok(Ok(()))
        }
    }
}

pub fn is_empty_query(error: &Error) -> bool {
    matches!(error, Error::Server(error) if error.code == EMPTY_QUERY)
}

fn require_schema(schema: &str) -> Result<(), AppError> {
    if schema == SCHEMA {
        Ok(())
    } else {
        Err(ErrorCode::TableNotFound.into())
    }
}

impl Deref for Session {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        self.connection
            .as_ref()
            .expect("an open session has a connection")
    }
}

impl DerefMut for Session {
    fn deref_mut(&mut self) -> &mut Connection {
        self.connection
            .as_mut()
            .expect("an open session has a connection")
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(connection) = self.connection.take() {
            abandon(self.link.clone(), connection, None);
        }
    }
}
