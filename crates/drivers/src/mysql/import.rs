use std::{collections::VecDeque, time::Instant};

use ig_core::{
    AppError, ByteSource, ErrorCode, ImportProgress, RowFormat, RowImport, RowImportMode,
    SqlImport, SqlImportReport, TablePath,
};
use mysql_async::Value;

use super::{
    column::TableColumn,
    condition::Values,
    errors::refused,
    relation::Relation,
    session::{Session, Transaction},
    split::Script,
};
use crate::transfer::{CsvReader, CsvRow, Text, record};

const MAX_BATCH_ROWS: usize = 500;
const MAX_BATCH_VALUES: usize = 60_000;
const MAX_BATCH_BYTES: usize = 1024 * 1024;
const OVERFLOW: &str = "9223372036854775807 + ";
const LEFT_OPEN: &str = "the file ends inside a transaction, so its changes were undone";
const KEEP_ZERO: &str = "SET sql_mode = CONCAT(@@sql_mode, ',NO_AUTO_VALUE_ON_ZERO')";

pub async fn import_sql(
    session: &mut Session,
    options: &SqlImport,
    source: &mut dyn ByteSource,
) -> Result<SqlImportReport, AppError> {
    let started = Instant::now();
    let mut script = Script::new(source);
    let mut report = SqlImportReport {
        statements: 0,
        failed: 0,
        errors: Vec::new(),
        elapsed_ms: 0,
    };
    let mut transaction = Transaction::start(session, options.transaction).await?;
    let mut last_line = 1;
    let mut was_stopped = false;
    while !was_stopped {
        let next = script.next(session.has_escapes).await;
        let read = next.and_then(|statement| match &statement {
            Some(found) => {
                let sql = found.sql()?.to_owned();
                Ok(statement.map(|statement| (statement, sql)))
            }
            None => Ok(None),
        });
        let (statement, sql) = match read {
            Ok(Some(next)) => next,
            Ok(None) => break,
            Err(error) => {
                let error = interrupted(error, report.statements, &transaction);
                return Err(session.undo_after(error).await);
            }
        };
        last_line = statement.line;
        let outcome = match transaction.admits(&statement) {
            Ok(true) => session.attempt(&sql).await?,
            Ok(false) => Ok(()),
            Err(failure) => Err(failure),
        };
        let outcome = match outcome {
            Ok(()) => {
                transaction.after_success(session, &statement).await?;
                Ok(())
            }
            Err(failure) => {
                let saved = transaction.after_failure(session, &failure).await?;
                let lines = [Some(failure.message), saved];
                Err(lines.into_iter().flatten().collect::<Vec<_>>().join("\n"))
            }
        };
        record(&mut report, last_line, outcome);
        was_stopped = report.failed > 0 && (options.stop_on_error || options.transaction);
    }
    if !was_stopped {
        if let Err(failure) = transaction.commit(session).await? {
            record(&mut report, last_line, Err(failure.message));
        } else if session.is_in_transaction().await? {
            let left_open = session.undo_after(refused(LEFT_OPEN)).await;
            let message = left_open.message.unwrap_or_default();
            record(&mut report, last_line, Err(message));
        }
    }
    report.elapsed_ms = started.elapsed().as_millis().try_into().unwrap_or(u64::MAX);
    Ok(report)
}

fn interrupted(error: AppError, statements: u64, transaction: &Transaction) -> AppError {
    if error.code != ErrorCode::ImportUnreadable {
        return error;
    }
    let lines = [error.message, transaction.saved_part()];
    let message = lines.into_iter().flatten().collect::<Vec<_>>().join("\n");
    let error = AppError {
        message: (!message.is_empty()).then_some(message),
        ..AppError::from(error.code)
    };
    error.with_progress(ImportProgress {
        statements,
        saved: transaction.saved_count(),
    })
}

pub async fn import_rows(
    session: &mut Session,
    table: TablePath<'_>,
    options: &RowImport,
    source: &mut dyn ByteSource,
) -> Result<u64, AppError> {
    session.run(KEEP_ZERO).await?;
    let relation = Relation::find(session, table).await?;
    let mut rows = Rows {
        text: Text::new(source),
        reader: Some(CsvReader::new(match options.format {
            RowFormat::Csv => b',',
            RowFormat::Tsv => b'\t',
        })),
        ready: VecDeque::new(),
    };
    let columns: Vec<_> = if options.header {
        let Some(header) = rows.next().await? else {
            return Ok(0);
        };
        let names = header.cells.into_iter().map(Option::unwrap_or_default);
        names
            .map(|name| relation.column(&name))
            .collect::<Result<_, _>>()?
    } else {
        relation.columns.iter().collect()
    };
    let target = Target::new(&relation, columns, options.mode)?;

    session.begin().await?;
    match load(session, &mut rows, &target).await {
        Ok(count) => {
            session.run("COMMIT").await?;
            Ok(count)
        }
        Err(error) => Err(session.undo_after(error).await),
    }
}

async fn load(
    session: &mut Session,
    rows: &mut Rows<'_>,
    target: &Target<'_>,
) -> Result<u64, AppError> {
    let mut count = 0;
    let mut batch = Batch::default();
    while let Some(row) = rows.next().await? {
        count += 1;
        target.add(&mut batch, row)?;
        let is_full = batch.lines.len() == MAX_BATCH_ROWS
            || batch.values.len() + target.columns.len() > MAX_BATCH_VALUES
            || batch.bytes > MAX_BATCH_BYTES;
        if is_full {
            target.insert(session, std::mem::take(&mut batch)).await?;
        }
    }
    if !batch.lines.is_empty() {
        target.insert(session, batch).await?;
    }
    Ok(count)
}

struct Rows<'a> {
    text: Text<'a>,
    reader: Option<CsvReader>,
    ready: VecDeque<CsvRow>,
}

impl Rows<'_> {
    async fn next(&mut self) -> Result<Option<CsvRow>, AppError> {
        while self.ready.is_empty()
            && let Some(reader) = &mut self.reader
        {
            match self.text.next().await? {
                Some(chunk) => self.ready.extend(reader.read(&chunk)?),
                None => {
                    self.ready.extend(reader.finish()?);
                    self.reader = None;
                }
            }
        }
        Ok(self.ready.pop_front())
    }
}

#[derive(Default)]
struct Batch {
    rows: Vec<String>,
    values: Vec<Value>,
    lines: Vec<u64>,
    bytes: usize,
}

struct Target<'a> {
    columns: Vec<&'a TableColumn>,
    insert: String,
    on_duplicate: String,
}

impl<'a> Target<'a> {
    fn new(
        relation: &'a Relation,
        columns: Vec<&'a TableColumn>,
        mode: RowImportMode,
    ) -> Result<Self, AppError> {
        let written: Vec<_> = columns.iter().filter(|c| !c.column.generated).collect();
        let names: Vec<_> = written.iter().map(|c| c.identifier.as_str()).collect();
        let on_duplicate = match mode {
            RowImportMode::Insert => String::new(),
            RowImportMode::Upsert => on_duplicate(&relation.key_columns()?, &names)?,
        };
        Ok(Self {
            insert: format!(
                "INSERT INTO {} ({}) VALUES ",
                relation.path,
                names.join(", ")
            ),
            columns,
            on_duplicate,
        })
    }

    fn add(&self, batch: &mut Batch, row: CsvRow) -> Result<(), AppError> {
        let CsvRow { line, cells } = row;
        if cells.len() != self.columns.len() {
            return Err(refused(format!(
                "line {line}: expected {} cells, found {}",
                self.columns.len(),
                cells.len()
            )));
        }
        let mut inputs = Vec::new();
        for (cell, column) in cells.into_iter().zip(&self.columns) {
            if column.column.generated {
                continue;
            }
            batch.bytes += cell.as_ref().map_or(0, String::len);
            inputs.push(match cell {
                None => "NULL".to_owned(),
                Some(text) => column
                    .bind(&text, &mut Values::Bound(&mut batch.values))
                    .map_err(|error| at_line(error, line))?,
            });
        }
        batch.rows.push(format!("({})", inputs.join(", ")));
        batch.lines.push(line);
        Ok(())
    }

    async fn insert(&self, session: &mut Session, batch: Batch) -> Result<(), AppError> {
        let statement = format!(
            "{}{}{}",
            self.insert,
            batch.rows.join(", "),
            self.on_duplicate
        );
        let inserted = session.execute(&statement, batch.values).await;
        inserted.map(drop).map_err(|mut error| {
            if let Some(message) = &mut error.message {
                if !self.on_duplicate.is_empty() && message.contains(OVERFLOW) {
                    *message = "A row has the same value in another unique key as a row \
                        that is already there"
                        .to_owned();
                } else if let Some((start, row)) = message.rsplit_once(" at row ")
                    && let Some(line) = row.parse::<usize>().ok().and_then(|row| {
                        let index = row.checked_sub(1)?;
                        batch.lines.get(index)
                    })
                {
                    *message = format!("line {line}: {start}");
                }
            }
            error
        })
    }
}

fn on_duplicate(keys: &[&TableColumn], names: &[&str]) -> Result<String, AppError> {
    if keys.is_empty() {
        return Err(ErrorCode::RowNoKey.into());
    }
    let is_missing = |key: &&&TableColumn| !names.contains(&key.identifier.as_str());
    if let Some(missing) = keys.iter().find(is_missing) {
        let name = &missing.column.name;
        return Err(refused(format!("the file has no column \"{name}\"")));
    }
    let is_key = |name: &str| keys.iter().any(|key| key.identifier == name);
    let same_row = keys.iter().map(|key| {
        let name = &key.identifier;
        let refuse = format!("{OVERFLOW}LENGTH(CONCAT({name}, 'x'))");
        format!("{name} = IF(IF({name} <=> VALUES({name}), 1, {refuse}), {name}, {name})")
    });
    let changes = names
        .iter()
        .filter(|name| !is_key(name))
        .map(|name| format!("{name} = VALUES({name})"));
    let changes: Vec<_> = same_row.chain(changes).collect();
    Ok(format!(" ON DUPLICATE KEY UPDATE {}", changes.join(", ")))
}

fn at_line(error: AppError, line: u64) -> AppError {
    AppError {
        message: error.message.map(|text| format!("line {line}: {text}")),
        ..error
    }
}
