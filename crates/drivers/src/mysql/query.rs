use std::{collections::HashSet, fmt::Write, time::Instant};

use async_trait::async_trait;
use ig_core::{
    AppError, Cell, ColumnKind, ErrorCode, ExplainRequest, QueryDriver, QueryPlace, QueryPlan,
    QueryRequest, QueryResults, ResultColumn, StatementError, StatementResult,
};
use mysql_async::{
    Column, Error, Value,
    consts::{ColumnFlags, ColumnType},
    prelude::Queryable,
};
use tokio::select;

use super::{
    Mysql,
    errors::{NOT_UNDONE, refused},
    session::{Failure, Session, Transaction, is_empty_query},
    split::{Reading, Script, Statement},
    value::{quote, text},
};
use crate::{common::shorten, transfer::WholeText};

const MAX_CELL_CHARACTERS: usize = 100_000;
const MAX_RESULT_BYTES: usize = 64 * 1024 * 1024;
const SHOW_WARNINGS: &str = "SHOW WARNINGS LIMIT 1000";
const BINARY_CHARSET: u16 = 63;
const SYNTAX_ERROR: u16 = 1064;
const SELECT_LIMIT: &str = "sql_select_limit";
const MENTIONED: &str = "\
SELECT ROUTINE_SCHEMA, ROUTINE_NAME, NULL FROM information_schema.ROUTINES
WHERE ROUTINE_TYPE = 'FUNCTION' AND ROUTINE_SCHEMA NOT IN ('sys', 'mysql')
    AND LOCATE(REPLACE(ROUTINE_NAME, '`', '``'), ?) > 0
UNION ALL
SELECT TABLE_SCHEMA, TABLE_NAME, VIEW_DEFINITION FROM information_schema.VIEWS
WHERE TABLE_SCHEMA NOT IN ('sys', 'mysql', 'information_schema', 'performance_schema')
    AND LOCATE(REPLACE(TABLE_NAME, '`', '``'), ?) > 0";
const WITHOUT_TRANSACTIONS: &str = "\
SELECT t.TABLE_SCHEMA, t.TABLE_NAME, t.TABLE_SCHEMA = DATABASE()
FROM information_schema.TABLES t
LEFT JOIN information_schema.ENGINES e ON e.ENGINE = t.ENGINE
WHERE t.TABLE_SCHEMA NOT IN ('sys', 'mysql', 'information_schema', 'performance_schema')
    AND t.TABLE_TYPE = 'BASE TABLE' AND COALESCE(e.TRANSACTIONS, 'NO') <> 'YES'
    AND LOCATE(LOWER(REPLACE(t.TABLE_NAME, '`', '``')), LOWER(?)) > 0
ORDER BY t.TABLE_SCHEMA, t.TABLE_NAME";

#[async_trait]
impl QueryDriver for Mysql {
    async fn query_place(&self) -> Result<QueryPlace, AppError> {
        Ok(QueryPlace { database: None })
    }

    async fn run_query(
        &self,
        database: Option<&str>,
        request: &QueryRequest,
    ) -> Result<QueryResults, AppError> {
        let (_running, cancelled) = self.queries.start(&request.query_id);
        let work = async {
            let link = self.link.for_database(database);
            let mut session = Session::open(link, request.schema.as_deref()).await?;
            let results = run(&mut session, request).await?;
            session.close().await;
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
        let link = self.link.for_database(database);
        let mut session = Session::open(link, request.schema.as_deref()).await?;
        let plan = explain(&mut session, request).await?;
        session.close().await;
        Ok(plan)
    }
}

async fn run(session: &mut Session, request: &QueryRequest) -> Result<QueryResults, AppError> {
    let row_limit = request.row_limit as usize;
    let mut limits = Limits::new(row_limit);
    let mut transaction = Transaction::start(session, request.transaction).await?;
    let mut source = WholeText::new(&request.sql);
    let mut script = Script::new(&mut source);
    let mut results = Vec::new();
    let mut was_stopped = false;
    while !was_stopped && let Some(statement) = script.next(session.has_escapes).await? {
        let sql = statement.sql()?;
        let failure = match transaction.admits(&statement) {
            Ok(true) => {
                let may_stop = limits.prepare(session, &statement, sql).await?;
                let (found, failure) = execute(session, &statement, may_stop, row_limit).await?;
                results.extend(found);
                failure
            }
            Ok(false) => {
                results.push(StatementResult {
                    sql: sql.to_owned(),
                    ..StatementResult::default()
                });
                None
            }
            Err(failure) => {
                results.push(StatementResult {
                    sql: sql.to_owned(),
                    error: Some(plain_error(failure.message.clone())),
                    ..StatementResult::default()
                });
                Some(failure)
            }
        };
        let Some(failure) = failure else {
            transaction.after_success(session, &statement).await?;
            continue;
        };
        let saved = transaction.after_failure(session, &failure).await?;
        if let Some(error) = results.last_mut().and_then(|last| last.error.as_mut()) {
            error.hint = saved;
        }
        was_stopped = request.stop_on_error || request.transaction;
    }
    let mut open_transaction = false;
    if !request.transaction {
        open_transaction = session.is_in_transaction().await?;
    } else if !was_stopped && let Err(failure) = transaction.commit(session).await? {
        results.push(StatementResult {
            sql: "COMMIT".to_owned(),
            error: Some(plain_error(failure.message)),
            ..StatementResult::default()
        });
    }
    Ok(QueryResults {
        results,
        open_transaction,
    })
}

struct Limits {
    enough: usize,
    is_managed: bool,
    is_set: bool,
}

impl Limits {
    fn new(row_limit: usize) -> Self {
        Self {
            enough: row_limit + 1,
            is_managed: true,
            is_set: false,
        }
    }

    async fn prepare(
        &mut self,
        session: &mut Session,
        statement: &Statement,
        sql: &str,
    ) -> Result<bool, AppError> {
        self.is_managed &= !sql.to_ascii_lowercase().contains(SELECT_LIMIT);
        let is_wanted = match statement.reading() {
            Reading::Nothing => return Ok(false),
            Reading::Details => return Ok(true),
            Reading::RowsWithEffect => false,
            Reading::Rows => !has_effect(session, sql).await,
        };
        if self.is_managed && is_wanted != self.is_set {
            let limit = if is_wanted {
                self.enough.to_string()
            } else {
                "DEFAULT".to_owned()
            };
            session
                .run(&format!("SET {SELECT_LIMIT} = {limit}"))
                .await?;
            self.is_set = is_wanted;
        }
        Ok(is_wanted)
    }
}

async fn has_effect(session: &mut Session, sql: &str) -> bool {
    sql.contains(":=") || with_definitions(session, sql).await.1
}

async fn with_definitions(session: &mut Session, sql: &str) -> (String, bool) {
    let mut seen = HashSet::new();
    let mut all = sql.to_owned();
    let mut text = sql.to_owned();
    let mut has_unknown = false;
    while !text.is_empty() {
        let values = vec![Value::from(&text), Value::from(&text)];
        let Ok(found) = session.query::<3>(MENTIONED, values).await else {
            return (all, true);
        };
        let mut definitions = String::new();
        for [schema, name, definition] in found {
            let name = name.unwrap_or_default();
            if !mentions(&text, &name) || !seen.insert((schema, name)) {
                continue;
            }
            match definition.filter(|definition| !definition.is_empty()) {
                Some(definition) => {
                    definitions.push('\n');
                    definitions.push_str(&definition);
                }
                None => has_unknown = true,
            }
        }
        all.push_str(&definitions);
        text = definitions;
    }
    (all, has_unknown)
}

fn mentions(text: &str, name: &str) -> bool {
    let text = text.to_lowercase();
    let name = name.replace('`', "``").to_lowercase();
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(&name).any(|(start, found)| {
        let before = text[..start].chars().next_back();
        let after = text[start + found.len()..].chars().next();
        !before.is_some_and(is_word) && !after.is_some_and(is_word)
    })
}

async fn execute(
    session: &mut Session,
    statement: &Statement,
    may_stop: bool,
    row_limit: usize,
) -> Result<(Vec<StatementResult>, Option<Failure>), AppError> {
    let sql = statement.sql()?;
    let started = Instant::now();
    let mut results = Vec::new();
    let mut failure = session.too_long(sql).map(Failure::from);
    let mut position = None;
    if failure.is_none() {
        let outcome = fetch(session, statement, may_stop, row_limit, &mut results).await?;
        session.follow_escapes();
        if let Err(error) = outcome
            && !is_empty_query(&error)
        {
            position = syntax_error_position(sql, &error);
            failure = Some(Failure::new(&error)?);
        }
    }
    if failure.is_some() || results.is_empty() {
        results.push(StatementResult {
            error: failure.as_ref().map(|failure| StatementError {
                position,
                ..plain_error(failure.message.clone())
            }),
            ..StatementResult::default()
        });
    }
    let elapsed_ms = started.elapsed().as_millis().try_into().unwrap_or(u64::MAX);
    for result in &mut results {
        sql.clone_into(&mut result.sql);
        result.elapsed_ms = elapsed_ms;
    }
    if session.conn.get_warnings() > 0 {
        let warnings: Vec<(String, u32, String)> =
            session.conn.query(SHOW_WARNINGS).await.unwrap_or_default();
        let notices = warnings
            .into_iter()
            .map(|(level, _, message)| format!("{}: {message}", level.to_uppercase()));
        if let Some(last) = results.last_mut() {
            last.notices = notices.collect();
        }
    }
    Ok((results, failure))
}

async fn fetch(
    session: &mut Session,
    statement: &Statement,
    may_stop: bool,
    row_limit: usize,
    results: &mut Vec<StatementResult>,
) -> Result<Result<(), Error>, AppError> {
    let sql = statement.sql()?;
    let is_change = statement.changes_rows();
    let read = read_results(session, sql, is_change, may_stop, row_limit, results).await;
    if let Ok(true) = read {
        stop_reading(session).await;
    }
    Ok(read.map(drop))
}

async fn read_results(
    session: &mut Session,
    sql: &str,
    is_change: bool,
    may_stop: bool,
    row_limit: usize,
    results: &mut Vec<StatementResult>,
) -> Result<bool, Error> {
    let mut running = session.conn.query_iter(sql).await?;
    let mut is_endless = false;
    let mut kept_bytes = 0;
    while let Some(columns) = running.columns()
        && !is_endless
    {
        if columns.is_empty() {
            let affected = running.affected_rows();
            running.next().await?;
            if results.is_empty() || affected > 0 {
                let is_change = is_change || affected > 0;
                results.push(StatementResult {
                    affected: is_change.then_some(affected),
                    ..StatementResult::default()
                });
            }
            continue;
        }
        let shown: Vec<_> = columns.iter().map(Shown::new).collect();
        let mut rows = Vec::new();
        let mut skipped = 0;
        while let Some(row) = running.next().await? {
            if rows.len() == row_limit || kept_bytes > MAX_RESULT_BYTES {
                skipped += 1;
                if skipped > 1 && may_stop {
                    is_endless = true;
                    break;
                }
                continue;
            }
            let values = row.unwrap_raw().into_iter();
            let cells: Vec<_> = values
                .zip(&shown)
                .map(|(value, shown)| shown.cell(value.unwrap_or(Value::NULL)))
                .collect();
            let sizes = cells.iter().flatten().map(|cell| cell.text.len());
            kept_bytes += sizes.sum::<usize>();
            rows.push(cells);
        }
        let count = (rows.len() + skipped) as u64;
        results.push(StatementResult {
            columns: Some(columns.iter().zip(shown).map(result_column).collect()),
            rows: Some(rows),
            truncated: skipped > 0,
            affected: is_change.then_some(count),
            ..StatementResult::default()
        });
    }
    Ok(is_endless)
}

async fn stop_reading(session: &mut Session) {
    let id = session.conn.id();
    if let Ok(mut other) = session.link.connect().await {
        let _ = other.query_drop(format!("KILL QUERY {id}")).await;
        let _ = other.disconnect().await;
    }
    let _ = session.try_run("DO 0").await;
}

struct Shown {
    type_name: String,
    kind: ColumnKind,
    form: Form,
}

enum Form {
    Text,
    Hex,
    Bits(usize),
}

impl Shown {
    fn new(column: &Column) -> Self {
        use ColumnType::*;
        let is_binary = column.character_set() == BINARY_CHARSET;
        let flags = column.flags();
        let (name, kind) = match column.column_type() {
            MYSQL_TYPE_TINY => ("tinyint", ColumnKind::Number),
            MYSQL_TYPE_SHORT => ("smallint", ColumnKind::Number),
            MYSQL_TYPE_INT24 => ("mediumint", ColumnKind::Number),
            MYSQL_TYPE_LONG => ("int", ColumnKind::Number),
            MYSQL_TYPE_LONGLONG => ("bigint", ColumnKind::Number),
            MYSQL_TYPE_FLOAT => ("float", ColumnKind::Number),
            MYSQL_TYPE_DOUBLE => ("double", ColumnKind::Number),
            MYSQL_TYPE_DECIMAL | MYSQL_TYPE_NEWDECIMAL => ("decimal", ColumnKind::Number),
            MYSQL_TYPE_YEAR => ("year", ColumnKind::Number),
            MYSQL_TYPE_DATE | MYSQL_TYPE_NEWDATE => ("date", ColumnKind::Date),
            MYSQL_TYPE_TIME | MYSQL_TYPE_TIME2 => ("time", ColumnKind::Time),
            MYSQL_TYPE_DATETIME | MYSQL_TYPE_DATETIME2 => ("datetime", ColumnKind::Timestamp),
            MYSQL_TYPE_TIMESTAMP | MYSQL_TYPE_TIMESTAMP2 => ("timestamp", ColumnKind::Timestamp),
            MYSQL_TYPE_JSON => ("json", ColumnKind::Json),
            MYSQL_TYPE_BIT => ("bit", ColumnKind::Other),
            MYSQL_TYPE_GEOMETRY => ("geometry", ColumnKind::Other),
            MYSQL_TYPE_VECTOR => ("vector", ColumnKind::Binary),
            MYSQL_TYPE_NULL => ("null", ColumnKind::Other),
            _ if flags.contains(ColumnFlags::ENUM_FLAG) => ("enum", ColumnKind::Enum),
            _ if flags.contains(ColumnFlags::SET_FLAG) => ("set", ColumnKind::Other),
            MYSQL_TYPE_TINY_BLOB
            | MYSQL_TYPE_BLOB
            | MYSQL_TYPE_MEDIUM_BLOB
            | MYSQL_TYPE_LONG_BLOB => {
                if is_binary {
                    ("blob", ColumnKind::Binary)
                } else {
                    ("text", ColumnKind::Text)
                }
            }
            MYSQL_TYPE_STRING if is_binary => ("binary", ColumnKind::Binary),
            MYSQL_TYPE_STRING => ("char", ColumnKind::Text),
            _ if is_binary => ("varbinary", ColumnKind::Binary),
            _ => ("varchar", ColumnKind::Text),
        };
        let is_unsigned = kind == ColumnKind::Number
            && name != "year"
            && flags.contains(ColumnFlags::UNSIGNED_FLAG);
        Self {
            type_name: if is_unsigned {
                format!("{name} unsigned")
            } else {
                name.to_owned()
            },
            form: match (name, kind) {
                ("bit", _) => Form::Bits(column.column_length() as usize),
                ("geometry", _) | (_, ColumnKind::Binary) => Form::Hex,
                _ => Form::Text,
            },
            kind,
        }
    }

    fn cell(&self, value: Value) -> Option<Cell> {
        let written = match (&self.form, value) {
            (Form::Hex, Value::Bytes(bytes)) => {
                let mut digits = "0x".to_owned();
                for byte in bytes.iter().take(MAX_CELL_CHARACTERS / 2) {
                    let _ = write!(digits, "{byte:02X}");
                }
                Some(digits)
            }
            (Form::Bits(length), Value::Bytes(bytes)) => {
                let digits: String = bytes.iter().map(|byte| format!("{byte:08b}")).collect();
                let start = digits.len().saturating_sub(*length);
                Some(digits[start..].to_owned())
            }
            (_, value) => text(value),
        };
        shorten(written, MAX_CELL_CHARACTERS)
    }
}

fn result_column((column, shown): (&Column, Shown)) -> ResultColumn {
    ResultColumn {
        name: column.name_str().into_owned(),
        type_name: shown.type_name,
        kind: shown.kind,
    }
}

fn plain_error(message: String) -> StatementError {
    StatementError {
        message,
        position: None,
        hint: None,
    }
}

fn syntax_error_position(sql: &str, error: &Error) -> Option<u32> {
    match error {
        Error::Server(error) if error.code == SYNTAX_ERROR => error_position(sql, &error.message),
        _ => None,
    }
}

fn error_position(sql: &str, message: &str) -> Option<u32> {
    let (rest, line) = message.rsplit_once("' at line ")?;
    let (_, near) = rest.split_once(" near '")?;
    let line: usize = line.trim().parse().ok()?;
    let line_start = match line {
        0 | 1 => 0,
        line => sql.match_indices('\n').nth(line - 2)?.0 + 1,
    };
    let start = if near.is_empty() {
        sql.len()
    } else {
        line_start + sql[line_start..].find(near)?
    };
    u32::try_from(sql[..start].chars().count() + 1).ok()
}

async fn explain(session: &mut Session, request: &ExplainRequest) -> Result<QueryPlan, AppError> {
    let mut source = WholeText::new(&request.sql);
    let mut script = Script::new(&mut source);
    let has_escapes = session.has_escapes;
    let (Some(statement), None) = (
        script.next(has_escapes).await?,
        script.next(has_escapes).await?,
    ) else {
        let message = "exactly one statement can be explained";
        return Err(AppError::with_message(ErrorCode::RequestInvalid, message));
    };
    let version = session.conn.server_version();
    let prefix = match (session.is_mariadb, request.analyze) {
        (false, true) if version < (8, 0, 18) => {
            let message = "MySQL can only measure a statement from version 8.0.18.";
            return Err(refused(message.to_owned()));
        }
        (false, false) if version < (8, 0, 16) => "EXPLAIN FORMAT=JSON",
        (false, false) => "EXPLAIN FORMAT=TREE",
        (false, true) => "EXPLAIN ANALYZE",
        (true, false) => "EXPLAIN FORMAT=JSON",
        (true, true) => "ANALYZE FORMAT=JSON",
    };
    let sql = statement.sql()?;
    if request.analyze
        && statement.may_write()
        && let Some(table) = find_without_transactions(session, sql).await?
    {
        return Err(refused(format!(
            "This was not run: table {table} has no transactions, so what the statement changes \
            could not be undone."
        )));
    }
    session.begin().await?;
    let explained = session
        .query_all(&format!("{prefix} {sql}"), Vec::new())
        .await;
    let rows = match explained {
        Ok(rows) => rows,
        Err(error) => return Err(session.undo_after(error).await),
    };
    if session.undo().await? {
        return Err(refused(NOT_UNDONE));
    }
    let lines: Vec<_> = rows.into_iter().flatten().flatten().collect();
    Ok(QueryPlan {
        plan: lines.join("\n").trim_end().to_owned(),
    })
}

async fn find_without_transactions(
    session: &mut Session,
    sql: &str,
) -> Result<Option<String>, AppError> {
    let (text, _) = with_definitions(session, sql).await;
    let tables = session
        .query::<3>(WITHOUT_TRANSACTIONS, vec![Value::from(&text)])
        .await?;
    let mut tables = tables.into_iter().filter_map(|[schema, name, is_current]| {
        let (schema, name) = (schema?, name?);
        let is_in_reach = is_current.as_deref() == Some("1") || mentions(&text, &schema);
        let is_named = is_in_reach && mentions(&text, &name);
        is_named.then(|| format!("{}.{}", quote(&schema), quote(&name)))
    });
    Ok(tables.next())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_place_of_a_syntax_error() {
        let message = |near: &str, line| {
            format!("You have an error in your SQL syntax; use near '{near}' at line {line}")
        };
        let sql = "SELECT 'ê', x,\n  FROM x;";

        assert_eq!(error_position(sql, &message("FROM x", 2)), Some(18));
        assert_eq!(error_position(sql, &message("x,\n  FROM x", 1)), Some(13));
        assert_eq!(error_position("SELECT (", &message("", 1)), Some(9));
        assert_eq!(error_position(sql, &message("nowhere", 2)), None);
        assert_eq!(error_position(sql, &message("x", 9)), None);
        assert_eq!(error_position(sql, "something else"), None);
    }
}
