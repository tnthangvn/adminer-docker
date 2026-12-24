use std::time::Instant;

use bytes::Bytes;
use ig_core::{
    AppError, ErrorCode, RowFormat, RowImport, RowImportMode, SqlImport, SqlImportReport,
};
use rusqlite::{Connection, Error, Statement, params_from_iter, types::Value};
use tokio::sync::mpsc::Receiver;

use super::{
    connection::Steps,
    errors::{from_sqlite, refused},
    query::{Transaction, elapsed_ms},
    relation::{Relation, TableColumn},
    rows::new_value,
    split::{self, Splitter},
};
use crate::transfer::{CsvReader, CsvRow, LEFT_OPEN, Saved, UNDONE, record, unreadable};

pub struct Feed(pub Receiver<Result<Option<Bytes>, AppError>>);

impl Feed {
    fn next(&mut self) -> Result<Option<Bytes>, AppError> {
        let chunk = self.0.blocking_recv();
        chunk.unwrap_or_else(|| Err(ErrorCode::QueryCancelled.into()))
    }
}

struct Script {
    feed: Feed,
    splitter: Splitter,
    is_complete: bool,
}

impl Script {
    fn next(&mut self) -> Result<Option<split::Statement>, AppError> {
        loop {
            let statement = self.splitter.next();
            if statement.is_some() || self.is_complete {
                return Ok(statement);
            }
            match self.feed.next()? {
                Some(chunk) => self.splitter.push(&chunk),
                None => {
                    self.splitter.complete();
                    self.is_complete = true;
                }
            }
        }
    }
}

pub fn import_sql(
    connection: &Connection,
    steps: &Steps,
    options: &SqlImport,
    feed: Feed,
) -> Result<SqlImportReport, AppError> {
    let started = Instant::now();
    let mut report = SqlImportReport {
        statements: 0,
        failed: 0,
        errors: Vec::new(),
        elapsed_ms: 0,
    };
    let mut saved = Saved::default();
    run_script(connection, steps, options, feed, &mut report, &mut saved)
        .map_err(|error| saved.explain(error, &report))?;
    report.elapsed_ms = elapsed_ms(started);
    Ok(report)
}

fn run_script(
    connection: &Connection,
    steps: &Steps,
    options: &SqlImport,
    feed: Feed,
    report: &mut SqlImportReport,
    saved: &mut Saved,
) -> Result<(), AppError> {
    let mut script = Script {
        feed,
        splitter: Splitter::new(),
        is_complete: false,
    };
    let mut transaction = Transaction::new(options.transaction.then_some("BEGIN IMMEDIATE"));
    let mut last_line = 1;
    let mut was_stopped = false;
    while let Some(statement) = script.next()? {
        steps.check()?;
        let sql = statement.sql()?;
        let was_open = !connection.is_autocommit();
        let outcome = transaction
            .admits(connection, &statement)
            .and_then(|must_run| {
                if must_run {
                    run(connection, sql)
                } else {
                    Ok(())
                }
            });
        let mut outcome = statement_outcome(outcome)?;
        let has_ended = was_open && connection.is_autocommit();
        if outcome.is_ok() {
            saved.add();
        }
        if has_ended && (outcome.is_err() || statement.starts_with(&["ROLLBACK"])) {
            saved.undo();
            outcome = Err(match outcome {
                Ok(()) => UNDONE.to_owned(),
                Err(message) => format!("{message}\n{UNDONE}"),
            });
        }
        if connection.is_autocommit() && !options.transaction {
            saved.keep();
        }
        last_line = statement.line;
        record(report, last_line, outcome);
        was_stopped = report.failed > 0 && (options.stop_on_error || options.transaction);
        if was_stopped {
            break;
        }
    }
    if !was_stopped {
        let outcome = statement_outcome(transaction.commit(connection))?;
        if outcome.is_err() {
            record(report, last_line, outcome);
        } else if !connection.is_autocommit() {
            record(report, last_line, Err(LEFT_OPEN.to_owned()));
        }
    }
    Ok(())
}

fn run(connection: &Connection, sql: &str) -> Result<(), Error> {
    let mut statement = connection.prepare(sql)?;
    let mut rows = statement.raw_query();
    while rows.next()?.is_some() {}
    Ok(())
}

fn statement_outcome(outcome: Result<(), Error>) -> Result<Result<(), String>, AppError> {
    let Err(error) = outcome else {
        return Ok(Ok(()));
    };
    let failure = from_sqlite(error);
    if failure.code != ErrorCode::QueryFailed {
        return Err(failure);
    }
    Ok(Err(failure.message.unwrap_or_default()))
}

pub fn import_rows(
    connection: &Connection,
    steps: &Steps,
    table: &str,
    options: &RowImport,
    mut feed: Feed,
) -> Result<u64, AppError> {
    let relation = Relation::find(connection, table)?;
    let mut reader = CsvReader::new(match options.format {
        RowFormat::Csv => b',',
        RowFormat::Tsv => b'\t',
    });
    let mut target = None;
    if !options.header {
        target = Some(Target::new(
            connection,
            &relation,
            relation.columns.iter().collect(),
            options,
        )?);
    }
    let mut count = 0;
    let mut is_complete = false;
    while !is_complete {
        let rows = match feed.next()? {
            Some(chunk) => reader.read(&chunk)?,
            None => {
                is_complete = true;
                reader.finish()?.into_iter().collect()
            }
        };
        for row in rows {
            steps.check()?;
            match &mut target {
                Some(target) => count += target.insert(&row)?,
                None => {
                    let names = row.cells.iter().map(|cell| cell.as_deref().unwrap_or(""));
                    let columns = names.map(|name| relation.column(name));
                    let columns = columns.collect::<Result<_, _>>()?;
                    target = Some(Target::new(connection, &relation, columns, options)?);
                }
            }
        }
    }
    Ok(count)
}

struct Target<'a> {
    columns: Vec<&'a TableColumn>,
    statement: Statement<'a>,
}

impl<'a> Target<'a> {
    fn new(
        connection: &'a Connection,
        relation: &Relation,
        columns: Vec<&'a TableColumn>,
        options: &RowImport,
    ) -> Result<Self, AppError> {
        let written = columns.iter().filter(|column| !column.column.generated);
        let written: Vec<_> = written.copied().collect();
        let conflict = match options.mode {
            RowImportMode::Insert => String::new(),
            RowImportMode::Upsert => on_conflict(relation, &written)?,
        };
        let places: Vec<_> = (1..=written.len())
            .map(|place| format!("?{place}"))
            .collect();
        let statement = format!(
            "INSERT INTO {} ({}) VALUES ({}){conflict}",
            relation.path,
            identifiers(&written),
            places.join(", ")
        );
        let statement = connection.prepare(&statement).map_err(from_sqlite)?;
        Ok(Self { columns, statement })
    }

    fn insert(&mut self, row: &CsvRow) -> Result<u64, AppError> {
        let line = row.line;
        let (expected, found) = (self.columns.len(), row.cells.len());
        if expected != found {
            let message = format!("line {line}: {expected} columns expected, {found} found");
            return Err(unreadable(message));
        }
        let cells = self.columns.iter().zip(&row.cells);
        let values = cells
            .filter(|(column, _)| !column.column.generated)
            .map(|(column, cell)| match cell {
                Some(text) => new_value(text, column),
                None => Value::Null,
            });
        let inserted = self.statement.execute(params_from_iter(values));
        inserted.map(|count| count as u64).map_err(|error| {
            let failure = from_sqlite(error);
            AppError {
                message: failure.message.map(|text| format!("line {line}: {text}")),
                ..failure
            }
        })
    }
}

fn on_conflict(relation: &Relation, columns: &[&TableColumn]) -> Result<String, AppError> {
    let is_key = |column: &TableColumn| column.column.primary_key;
    let keys: Vec<_> = relation.key.iter().filter(|key| is_key(key)).collect();
    if keys.is_empty() {
        return Err(ErrorCode::RowNoKey.into());
    }
    let is_given = |key: &TableColumn| columns.iter().any(|c| c.identifier == key.identifier);
    if let Some(missing) = keys.iter().find(|key| !is_given(key)) {
        let name = &missing.column.name;
        return Err(refused(format!("the file has no column \"{name}\"")));
    }
    let changes: Vec<_> = columns
        .iter()
        .filter(|column| !is_key(column))
        .map(|column| format!("{0} = excluded.{0}", column.identifier))
        .collect();
    let action = if changes.is_empty() {
        "NOTHING".to_owned()
    } else {
        format!("UPDATE SET {}", changes.join(", "))
    };
    Ok(format!(" ON CONFLICT ({}) DO {action}", identifiers(&keys)))
}

fn identifiers(columns: &[&TableColumn]) -> String {
    let names: Vec<_> = columns.iter().map(|c| c.identifier.as_str()).collect();
    names.join(", ")
}
