use std::time::Instant;

use async_trait::async_trait;
use futures_util::TryStreamExt;
use ig_core::{
    AppError, ColumnKind, ErrorCode, ExplainRequest, QueryDriver, QueryPlace, QueryPlan,
    QueryRequest, QueryResults, ResultColumn, StatementError, StatementResult,
};
use tokio::{pin, select};
use tokio_postgres::{
    Error, SimpleQueryMessage,
    error::ErrorPosition,
    types::{Kind, Type},
};

use super::{
    Postgres,
    column::column_kind,
    errors::while_querying,
    script::{Copied, HAS_NO_END, Script, copy_in, unsupported_command},
    session::Session,
    split::{Piece, Statement, TransactionControl},
    volatility::may_write_or_lock,
};
use crate::{
    common::shorten,
    transfer::{ENDS_THE_TRANSACTION, SKIPPED_CONTROL, WholeText},
};

const MAX_CELL_CHARACTERS: usize = 100_000;
const MAX_RESULT_BYTES: usize = 64 * 1024 * 1024;
const COLUMN_TYPES: &str = "\
SELECT format_type(t.oid, NULL) FROM unnest($1::oid[]) WITH ORDINALITY t (oid, position)
ORDER BY t.position";

#[async_trait]
impl QueryDriver for Postgres {
    async fn query_place(&self) -> Result<QueryPlace, AppError> {
        let database = Some(self.home_database().await?);
        Ok(QueryPlace { database })
    }

    async fn run_query(
        &self,
        database: Option<&str>,
        request: &QueryRequest,
    ) -> Result<QueryResults, AppError> {
        let (_running, cancelled) = self.queries.start(&request.query_id);
        let work = async {
            if request.sql.to_ascii_lowercase().contains("database") {
                self.release_idle();
            }
            let schema = request.schema.as_deref();
            let session = self.open_session(database, schema).await?;
            let results = run(&session, request).await?;
            session.close();
            Ok(results)
        };
        select! {
            results = work => results,
            Ok(()) = cancelled => Err(ErrorCode::QueryCancelled.into()),
        }
    }

    fn cancel_query(&self, query_id: &str) {
        self.queries.cancel(query_id);
    }

    async fn explain(
        &self,
        database: Option<&str>,
        request: &ExplainRequest,
    ) -> Result<QueryPlan, AppError> {
        let schema = request.schema.as_deref();
        let session = self.open_session(database, schema).await?;
        let plan = explain(&session, request).await?;
        session.close();
        Ok(plan)
    }
}

impl Postgres {
    async fn open_session(
        &self,
        database: Option<&str>,
        schema: Option<&str>,
    ) -> Result<Session, AppError> {
        let database = match database {
            Some(database) => database.to_owned(),
            None => self.home_database().await?,
        };
        let session = Session::open(self.link.for_database(&database)).await?;
        if let Some(schema) = schema {
            session.use_schema(schema).await?;
        }
        Ok(session)
    }
}

async fn run(session: &Session, request: &QueryRequest) -> Result<QueryResults, AppError> {
    let mut source = WholeText::new(&request.sql);
    let mut script = Script::new(&mut source);
    if request.transaction {
        session.run("BEGIN").await?;
    }
    let mut results = Vec::new();
    let mut open_transaction = false;
    let mut has_stopped = false;
    while let Some(piece) = script.next().await? {
        let result = match piece {
            Piece::Statement(statement) => {
                if statement.copy_target.is_some() {
                    open_transaction = session.is_in_transaction().await?;
                }
                match statement.transaction_control() {
                    Some(control) if request.transaction => ignore_or_refuse(&statement, control)?,
                    _ => {
                        let row_limit = request.row_limit as usize;
                        execute(session, &mut script, &statement, row_limit).await?
                    }
                }
            }
            Piece::Command { text, .. } => StatementResult {
                error: Some(plain_error(unsupported_command(&text))),
                sql: text,
                ..StatementResult::default()
            },
            Piece::CopyData(_) | Piece::CopyEnd | Piece::CopyCutOff => continue,
        };
        let has_failed = result.error.is_some();
        results.push(result);
        let must_stop = request.stop_on_error || request.transaction || session.is_unusable();
        if has_failed && must_stop {
            has_stopped = true;
            break;
        }
    }
    if request.transaction {
        if !has_stopped && let Err(error) = session.batch_execute("COMMIT").await {
            results.push(StatementResult {
                sql: "COMMIT".to_owned(),
                error: Some(statement_error(session, &error)?),
                ..StatementResult::default()
            });
        }
        open_transaction = false;
    } else if !session.is_unusable() {
        open_transaction = session.is_in_transaction().await?;
    }
    Ok(QueryResults {
        results,
        open_transaction,
    })
}

fn plain_error(message: impl Into<String>) -> StatementError {
    StatementError {
        message: message.into(),
        position: None,
        hint: None,
    }
}

fn ignore_or_refuse(
    statement: &Statement,
    control: TransactionControl,
) -> Result<StatementResult, AppError> {
    let mut result = StatementResult {
        sql: statement.sql()?.to_owned(),
        ..StatementResult::default()
    };
    if control == TransactionControl::Undo {
        result.error = Some(plain_error(ENDS_THE_TRANSACTION));
    } else {
        result.notices.push(SKIPPED_CONTROL.to_owned());
    }
    Ok(result)
}

async fn execute(
    session: &Session,
    script: &mut Script<'_>,
    statement: &Statement,
    row_limit: usize,
) -> Result<StatementResult, AppError> {
    let sql = statement.sql()?;
    let mut result = StatementResult {
        sql: sql.to_owned(),
        ..StatementResult::default()
    };
    let started = Instant::now();
    let outcome = if let Some(target) = statement.copy_target.clone() {
        match copy_in(session, statement, target, script).await? {
            Copied::Rows(rows) => {
                result.affected = Some(rows);
                Ok(())
            }
            Copied::Refused(error) => Err(error),
            Copied::CutOff => {
                result.error = Some(plain_error(HAS_NO_END));
                Ok(())
            }
        }
    } else {
        fetch(session, statement, sql, row_limit, &mut result).await
    };
    if let Err(error) = outcome {
        let mut error = statement_error(session, &error)?;
        if statement.copy_target.is_some() {
            error.position = None;
        }
        result.error = Some(error);
        result.columns = None;
        result.rows = None;
        result.truncated = false;
    }
    result.elapsed_ms = started.elapsed().as_millis().try_into().unwrap_or(u64::MAX);
    result.notices = session.take_notices();
    Ok(result)
}

async fn fetch(
    session: &Session,
    statement: &Statement,
    sql: &str,
    row_limit: usize,
    result: &mut StatementResult,
) -> Result<(), Error> {
    let prepared = session.prepare(sql).await?;
    let columns = prepared.columns();
    if !columns.is_empty() {
        let types: Vec<_> = columns.iter().map(|column| column.type_().oid()).collect();
        let names = session
            .query_typed(COLUMN_TYPES, &[(&types, Type::OID_ARRAY)])
            .await?;
        let columns = columns.iter().zip(names).map(|(column, name)| {
            Ok(ResultColumn {
                name: column.name().to_owned(),
                type_name: name.try_get(0)?,
                kind: result_kind(column.type_()),
            })
        });
        result.columns = Some(columns.collect::<Result<_, Error>>()?);
        result.rows = Some(Vec::new());
    }

    let running = if statement.only_reads() && !may_write_or_lock(session, sql).await? {
        let enough = row_limit + 1;
        let limited = format!("SELECT * FROM (\n{sql}\n) AS result LIMIT {enough}");
        session.simple_query_raw(&limited).await?
    } else {
        session.simple_query_raw(sql).await?
    };
    pin!(running);
    let mut kept_bytes = 0;
    while let Some(message) = running.try_next().await? {
        match message {
            SimpleQueryMessage::Row(row) => {
                let rows = result.rows.get_or_insert_default();
                if rows.len() == row_limit || kept_bytes > MAX_RESULT_BYTES {
                    result.truncated = true;
                    continue;
                }
                let mut cells = Vec::with_capacity(row.len());
                for index in 0..row.len() {
                    let cell = row.try_get(index)?;
                    let cell = shorten(cell.map(str::to_owned), MAX_CELL_CHARACTERS);
                    kept_bytes += cell.as_ref().map_or(0, |cell| cell.text.len());
                    cells.push(cell);
                }
                rows.push(cells);
            }
            SimpleQueryMessage::CommandComplete(count)
                if statement.changes_rows() || result.columns.is_none() && count > 0 =>
            {
                result.affected = Some(count);
            }
            _ => {}
        }
    }
    Ok(())
}

fn result_kind(kind: &Type) -> ColumnKind {
    match kind.kind() {
        Kind::Enum(_) => ColumnKind::Enum,
        Kind::Array(_) => ColumnKind::Array,
        Kind::Domain(base) => result_kind(base),
        _ if kind.schema() == "pg_catalog" => column_kind(Some(kind.name())),
        _ => ColumnKind::Other,
    }
}

fn statement_error(session: &Session, error: &Error) -> Result<StatementError, AppError> {
    let failure = while_querying(error);
    if failure.code == ErrorCode::ConnectionLost {
        return Err(failure);
    }
    let database_error = error.as_db_error();
    Ok(StatementError {
        message: session.describe(error),
        position: database_error.and_then(|error| match error.position()? {
            ErrorPosition::Original(position) => Some(*position),
            ErrorPosition::Internal { .. } => None,
        }),
        hint: database_error.and_then(|error| error.hint().map(str::to_owned)),
    })
}

async fn explain(session: &Session, request: &ExplainRequest) -> Result<QueryPlan, AppError> {
    let mut source = WholeText::new(&request.sql);
    let mut script = Script::new(&mut source);
    let (Some(Piece::Statement(statement)), None) = (script.next().await?, script.next().await?)
    else {
        let message = "exactly one statement can be explained";
        return Err(AppError::with_message(ErrorCode::RequestInvalid, message));
    };
    let options = if request.analyze {
        "(ANALYZE, BUFFERS) "
    } else {
        ""
    };
    session.run("BEGIN").await?;
    let answer = session
        .simple_query(&format!("EXPLAIN {options}{}", statement.sql()?))
        .await
        .map_err(|error| while_querying(&error))?;
    session.run("ROLLBACK").await?;
    let lines = answer.iter().filter_map(|message| match message {
        SimpleQueryMessage::Row(row) => row.get(0),
        _ => None,
    });
    Ok(QueryPlan {
        plan: lines.collect::<Vec<_>>().join("\n"),
    })
}
