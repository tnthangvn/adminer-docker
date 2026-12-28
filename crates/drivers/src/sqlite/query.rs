use std::{collections::HashMap, time::Instant};

use async_trait::async_trait;
use ig_core::{
    AppError, ColumnKind, ErrorCode, ExplainRequest, QueryDriver, QueryPlace, QueryPlan,
    QueryRequest, QueryResults, ResultColumn, StatementError, StatementResult,
};
use rusqlite::{Connection, Error, ffi, types::ValueRef};
use tokio::select;

use super::{
    Sqlite,
    connection::{Access, Steps},
    errors::{from_sqlite, refused},
    split::{Splitter, Statement},
    value::{Affinity, column_kind, display},
};
use crate::transfer::{ENDS_THE_TRANSACTION, SKIPPED_CONTROL};

const MAX_CELL_CHARACTERS: usize = 100_000;
const MAX_RESULT_BYTES: usize = 64 * 1024 * 1024;

#[async_trait]
impl QueryDriver for Sqlite {
    async fn query_place(&self) -> Result<QueryPlace, AppError> {
        Err(ErrorCode::Unsupported.into())
    }

    async fn run_query(
        &self,
        database: Option<&str>,
        request: &QueryRequest,
    ) -> Result<QueryResults, AppError> {
        self.check_query_place(database, request.schema.as_deref())?;
        let (_running, cancelled) = self.queries.start(&request.query_id);
        let request = request.clone();
        let work = self
            .file
            .run_steps(Access::Unwrapped, move |connection, steps| {
                run(connection, steps, &request)
            });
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
        self.check_query_place(database, request.schema.as_deref())?;
        let request = request.clone();
        self.file
            .run(Access::Unwrapped, move |connection| {
                explain(connection, &request)
            })
            .await
    }
}

pub struct Transaction {
    begin: Option<&'static str>,
    has_begun: bool,
}

impl Transaction {
    pub fn new(begin: Option<&'static str>) -> Self {
        Self {
            begin,
            has_begun: false,
        }
    }

    pub fn admits(
        &mut self,
        connection: &Connection,
        statement: &Statement,
    ) -> Result<bool, Error> {
        let Some(begin) = self.begin else {
            return Ok(true);
        };
        if !self.has_begun && statement.starts_with(&["PRAGMA", "FOREIGN_KEYS"]) {
            return Ok(true);
        }
        let controls = [&["BEGIN"], &["COMMIT"], &["END"]];
        if controls.iter().any(|words| statement.starts_with(*words)) {
            return Ok(false);
        }
        if statement.undoes_everything() {
            let code = ffi::Error::new(ffi::SQLITE_ERROR);
            let message = ENDS_THE_TRANSACTION.to_owned();
            return Err(Error::SqliteFailure(code, Some(message)));
        }
        if connection.is_autocommit() {
            connection.execute_batch(begin)?;
            self.has_begun = true;
        }
        Ok(true)
    }

    pub fn commit(&self, connection: &Connection) -> Result<(), Error> {
        if self.begin.is_some() && !connection.is_autocommit() {
            connection.execute_batch("COMMIT")?;
        }
        Ok(())
    }
}

fn run(
    connection: &Connection,
    steps: &Steps,
    request: &QueryRequest,
) -> Result<QueryResults, AppError> {
    let mut transaction = Transaction::new(request.transaction.then_some("BEGIN"));
    let mut results = Vec::new();
    let mut has_failed = false;
    for statement in statements(&request.sql) {
        steps.check()?;
        let result = execute(
            connection,
            &mut transaction,
            &statement,
            request.row_limit as usize,
        )?;
        has_failed = result.error.is_some();
        results.push(result);
        if has_failed && (request.stop_on_error || request.transaction) {
            break;
        }
    }
    if request.transaction
        && !has_failed
        && let Err(error) = transaction.commit(connection)
    {
        results.push(StatementResult {
            sql: "COMMIT".to_owned(),
            error: Some(statement_error(error, "")?),
            ..StatementResult::default()
        });
    }
    Ok(QueryResults {
        results,
        open_transaction: !request.transaction && !connection.is_autocommit(),
    })
}

fn statements(sql: &str) -> impl Iterator<Item = Statement> {
    let mut splitter = Splitter::new();
    splitter.push(sql.as_bytes());
    splitter.complete();
    std::iter::from_fn(move || splitter.next())
}

fn execute(
    connection: &Connection,
    transaction: &mut Transaction,
    statement: &Statement,
    row_limit: usize,
) -> Result<StatementResult, AppError> {
    let sql = statement.sql()?;
    let mut result = StatementResult {
        sql: sql.to_owned(),
        ..StatementResult::default()
    };
    let started = Instant::now();
    let outcome = match transaction.admits(connection, statement) {
        Ok(true) => fetch(connection, statement, sql, row_limit, &mut result),
        Ok(false) => {
            result.notices.push(SKIPPED_CONTROL.to_owned());
            Ok(())
        }
        Err(error) => Err(error),
    };
    if let Err(error) = outcome {
        result.error = Some(statement_error(error, sql)?);
        result.columns = None;
        result.rows = None;
        result.truncated = false;
    }
    result.elapsed_ms = elapsed_ms(started);
    Ok(result)
}

pub fn elapsed_ms(started: Instant) -> u64 {
    started.elapsed().as_millis().try_into().unwrap_or(u64::MAX)
}

fn fetch(
    connection: &Connection,
    statement: &Statement,
    sql: &str,
    row_limit: usize,
    result: &mut StatementResult,
) -> Result<(), Error> {
    let mut prepared = connection.prepare(sql)?;
    let only_reads = prepared.readonly();
    let mut columns: Vec<_> = prepared
        .columns()
        .map(|column| {
            let type_name = column.decl_type().unwrap_or_default();
            ResultColumn {
                name: column.name().to_owned(),
                type_name: type_name.to_owned(),
                kind: result_kind(type_name),
            }
        })
        .collect();
    let mut found = Vec::new();
    let mut kept_bytes = 0;
    let mut rows = prepared.raw_query();
    while let Some(row) = rows.next()? {
        if found.len() == row_limit || kept_bytes > MAX_RESULT_BYTES {
            result.truncated = true;
            if only_reads {
                break;
            }
            continue;
        }
        let mut cells = Vec::with_capacity(columns.len());
        for (index, column) in columns.iter_mut().enumerate() {
            let value = row.get_ref(index)?;
            if column.type_name.is_empty() {
                (column.type_name, column.kind) = stored_type(value);
            }
            let cell = display(value, ColumnKind::Other, MAX_CELL_CHARACTERS);
            kept_bytes += cell.as_ref().map_or(0, |cell| cell.text.len());
            cells.push(cell);
        }
        found.push(cells);
    }
    drop(rows);
    if statement.changes_rows() && !only_reads {
        result.affected = Some(connection.changes());
    }
    if !columns.is_empty() {
        result.columns = Some(columns);
        result.rows = Some(found);
    }
    Ok(())
}

fn result_kind(type_name: &str) -> ColumnKind {
    match column_kind(type_name, Affinity::of(type_name, false)) {
        ColumnKind::Boolean => ColumnKind::Number,
        kind => kind,
    }
}

fn stored_type(value: ValueRef<'_>) -> (String, ColumnKind) {
    let (name, kind) = match value {
        ValueRef::Null => ("", ColumnKind::Other),
        ValueRef::Integer(_) => ("INTEGER", ColumnKind::Number),
        ValueRef::Real(_) => ("REAL", ColumnKind::Number),
        ValueRef::Text(_) => ("TEXT", ColumnKind::Text),
        ValueRef::Blob(_) => ("BLOB", ColumnKind::Binary),
    };
    (name.to_owned(), kind)
}

fn statement_error(error: Error, sql: &str) -> Result<StatementError, AppError> {
    let position = match &error {
        Error::SqlInputError { offset, .. } => usize::try_from(*offset)
            .ok()
            .and_then(|offset| sql.get(..offset))
            .and_then(|before| u32::try_from(before.chars().count() + 1).ok()),
        _ => None,
    };
    let failure = from_sqlite(error);
    if failure.code != ErrorCode::QueryFailed {
        return Err(failure);
    }
    Ok(StatementError {
        message: failure.message.unwrap_or_default(),
        position,
        hint: None,
    })
}

fn explain(connection: &Connection, request: &ExplainRequest) -> Result<QueryPlan, AppError> {
    let mut statements = statements(&request.sql);
    let (Some(statement), None) = (statements.next(), statements.next()) else {
        let message = "exactly one statement can be explained";
        return Err(AppError::with_message(ErrorCode::RequestInvalid, message));
    };
    let sql = statement.sql()?;
    let mut lines = plan(connection, sql).map_err(from_sqlite)?;
    if request.analyze {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.extend(measure(connection, &statement, sql)?);
    }
    Ok(QueryPlan {
        plan: lines.join("\n"),
    })
}

fn plan(connection: &Connection, sql: &str) -> Result<Vec<String>, Error> {
    let mut prepared = connection.prepare(&format!("EXPLAIN QUERY PLAN {sql}"))?;
    let mut rows = prepared.raw_query();
    let mut depths: HashMap<i64, usize> = HashMap::new();
    let mut lines = Vec::new();
    while let Some(row) = rows.next()? {
        let depth = depths.get(&row.get(1)?).map_or(0, |depth| depth + 1);
        depths.insert(row.get(0)?, depth);
        lines.push(format!(
            "{}{}",
            "  ".repeat(depth),
            row.get::<_, String>(3)?
        ));
    }
    Ok(lines)
}

fn measure(
    connection: &Connection,
    statement: &Statement,
    sql: &str,
) -> Result<Vec<String>, AppError> {
    let ends_transaction = [&["COMMIT"], &["END"], &["ROLLBACK"]];
    if ends_transaction
        .iter()
        .any(|words| statement.starts_with(*words))
    {
        return Err(refused("this statement cannot be measured"));
    }
    connection.execute_batch("BEGIN").map_err(from_sqlite)?;
    let started = Instant::now();
    let mut result = StatementResult::default();
    fetch(connection, statement, sql, usize::MAX, &mut result).map_err(from_sqlite)?;
    let elapsed = started.elapsed();
    connection.execute_batch("ROLLBACK").map_err(from_sqlite)?;
    let rows = result.affected.unwrap_or_else(|| {
        let rows = result.rows.as_ref().map_or(0, Vec::len);
        rows as u64
    });
    Ok(vec![
        format!("Rows: {rows}"),
        format!("Time: {:.3} ms", elapsed.as_secs_f64() * 1000.0),
    ])
}
