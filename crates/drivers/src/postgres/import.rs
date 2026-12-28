use std::{collections::HashSet, time::Instant};

use bytes::{Bytes, BytesMut};
use futures_util::SinkExt;
use ig_core::{
    AppError, ByteSource, ErrorCode, RowFormat, RowImport, RowImportMode, SqlImport,
    SqlImportReport, TablePath,
};
use tokio_postgres::{
    Error,
    error::{DbError, Severity},
    types::Type,
};

use super::{
    browse::collect,
    column::TableColumn,
    errors::{describe, while_querying},
    relation::Relation,
    script::{Copied, HAS_NO_END, Script, copy_in, unsupported_command},
    session::{Session, TransactionState},
    split::{Piece, Statement, TransactionControl},
};
use crate::transfer::{ENDS_THE_TRANSACTION, LEFT_OPEN, Saved, Text, UNDONE, record, unreadable};

const MAX_HEADER_BYTES: usize = 1024 * 1024;
const IGNORED_COMMANDS: [&str; 2] = ["\\restrict", "\\unrestrict"];
const STAGING: &str = "pg_temp.import_rows";
const GENERATED_COLUMNS: &str = "\
SELECT attname::text FROM pg_attribute
WHERE attrelid = $1::text::regclass AND attgenerated <> '' AND NOT attisdropped";

pub async fn import_sql(
    session: &Session,
    options: &SqlImport,
    source: &mut dyn ByteSource,
) -> Result<SqlImportReport, AppError> {
    let started = Instant::now();
    let mut report = SqlImportReport::default();
    let mut saved = Saved::default();
    run_script(session, options, source, &mut report, &mut saved)
        .await
        .map_err(|error| saved.explain(error, &report))?;
    report.elapsed_ms = started.elapsed().as_millis().try_into().unwrap_or(u64::MAX);
    Ok(report)
}

async fn run_script(
    session: &Session,
    options: &SqlImport,
    source: &mut dyn ByteSource,
    report: &mut SqlImportReport,
    saved: &mut Saved,
) -> Result<(), AppError> {
    let mut script = Script::new(source);
    if options.transaction {
        session.run("BEGIN").await?;
    }
    let mut last_line = 1;
    let mut is_open = options.transaction;
    let mut has_stopped = false;
    while let Some(piece) = script.next().await? {
        let (line, outcome) = match piece {
            Piece::Statement(statement) => {
                let line = statement.line;
                let control = statement.transaction_control();
                let outcome = match control {
                    Some(TransactionControl::Undo) if options.transaction => {
                        Err(ENDS_THE_TRANSACTION.to_owned())
                    }
                    Some(_) if options.transaction => Ok(()),
                    _ => {
                        let will_undo = control == Some(TransactionControl::Undo)
                            || control == Some(TransactionControl::Commit)
                                && report.failed > 0
                                && session.transaction_state().await? == TransactionState::Failed;
                        let mut outcome = run_statement(session, &statement, &mut script).await?;
                        if outcome.is_ok() {
                            if is_open && statement.undoes_everything() {
                                outcome = Err(UNDONE.to_owned());
                            }
                            saved.add();
                            if will_undo {
                                saved.undo();
                            }
                            is_open = match control {
                                Some(TransactionControl::Begin) => true,
                                Some(_) => statement.opens_next_transaction(),
                                None => is_open,
                            };
                            if !is_open || control == Some(TransactionControl::Commit) {
                                saved.keep();
                            }
                        }
                        outcome
                    }
                };
                (line, outcome)
            }
            Piece::Command { text, .. }
                if IGNORED_COMMANDS.iter().any(|name| text.starts_with(name)) =>
            {
                continue;
            }
            Piece::Command { text, line } => (line, Err(unsupported_command(&text))),
            Piece::CopyData(_) | Piece::CopyEnd | Piece::CopyCutOff => continue,
        };
        last_line = line;
        record(report, line, outcome);
        let must_stop = options.stop_on_error || options.transaction || session.is_unusable();
        has_stopped = report.failed > 0 && must_stop;
        if has_stopped {
            break;
        }
    }
    if has_stopped {
        return Ok(());
    }
    if options.transaction {
        let outcome = statement_outcome(session, session.batch_execute("COMMIT").await)?;
        if outcome.is_err() {
            record(report, last_line, outcome);
        }
    } else if session.is_in_transaction().await? {
        record(report, last_line, Err(LEFT_OPEN.to_owned()));
    }
    Ok(())
}

async fn run_statement(
    session: &Session,
    statement: &Statement,
    script: &mut Script<'_>,
) -> Result<Result<(), String>, AppError> {
    let outcome = match statement.copy_target.clone() {
        Some(target) => match copy_in(session, statement, target, script).await? {
            Copied::Rows(_) => Ok(()),
            Copied::Refused(error) => Err(error),
            Copied::CutOff => return Ok(Err(HAS_NO_END.to_owned())),
        },
        None => session.batch_execute(statement.sql()?).await,
    };
    statement_outcome(session, outcome)
}

pub fn statement_outcome(
    session: &Session,
    outcome: Result<(), Error>,
) -> Result<Result<(), String>, AppError> {
    let Err(error) = outcome else {
        return Ok(Ok(()));
    };
    let failure = while_querying(&error);
    let severity = error.as_db_error().and_then(DbError::parsed_severity);
    if failure.code == ErrorCode::ConnectionLost && severity != Some(Severity::Error) {
        return Err(failure);
    }
    Ok(Err(session.describe(&error)))
}

pub async fn import_rows(
    session: &Session,
    table: TablePath<'_>,
    options: &RowImport,
    source: &mut dyn ByteSource,
) -> Result<u64, AppError> {
    let relation = Relation::find(session, table).await?;
    let mut text = Text::new(source);
    let delimiter = match options.format {
        RowFormat::Csv => ',',
        RowFormat::Tsv => '\t',
    };
    let mut start = Bytes::new();
    let mut columns: Vec<_> = relation.columns.iter().collect();
    if options.header {
        start = read_header(&mut text).await?;
        if start.is_empty() {
            return Ok(0);
        }
        columns = header_names(&start, delimiter)?
            .iter()
            .map(|name| relation.column(name))
            .collect::<Result<_, _>>()?;
    }

    let generated = generated_columns(session, &relation.path).await?;
    let is_generated = |column: &&TableColumn| generated.contains(&column.column.name);
    let is_staged = options.mode == RowImportMode::Upsert || columns.iter().any(is_generated);
    let names = identifiers(&columns);
    let target = if is_staged {
        let create = format!(
            "CREATE TEMP TABLE import_rows ON COMMIT DROP AS SELECT {names} FROM {} WITH NO DATA",
            relation.path
        );
        session.run(&create).await?;
        STAGING
    } else {
        &relation.path
    };
    let copy = format!(
        "COPY {target} ({names}) FROM STDIN (FORMAT csv, DELIMITER '{delimiter}', HEADER {})",
        options.header
    );
    let rows = send_rows(session, &copy, start, &mut text)
        .await?
        .map_err(|error| rejected(&error))?;
    if !is_staged {
        return Ok(rows);
    }

    columns.retain(|column| !is_generated(column));
    let conflict = match options.mode {
        RowImportMode::Insert => String::new(),
        RowImportMode::Upsert => on_conflict(&relation, &columns)?,
    };
    let names = identifiers(&columns);
    let insert = format!(
        "INSERT INTO {} ({names}) OVERRIDING SYSTEM VALUE SELECT {names} FROM {STAGING}{conflict}",
        relation.path
    );
    session
        .execute(&insert, &[])
        .await
        .map_err(|error| rejected(&error))
}

async fn send_rows(
    session: &Session,
    copy: &str,
    start: Bytes,
    text: &mut Text<'_>,
) -> Result<Result<u64, Error>, AppError> {
    let mut sink = match session.start_copy(copy).await {
        Ok(sink) => sink,
        Err(error) => return Ok(Err(error)),
    };
    let mut next = Some(start);
    while let Some(chunk) = next {
        if let Err(error) = sink.send(chunk).await {
            return Ok(Err(error));
        }
        next = text.next().await?;
    }
    Ok(sink.as_mut().finish().await)
}

async fn generated_columns(session: &Session, path: &str) -> Result<HashSet<String>, AppError> {
    let rows = session
        .query_typed(GENERATED_COLUMNS, &[(&path, Type::TEXT)])
        .await
        .map_err(|error| while_querying(&error))?;
    Ok(collect(&rows, |row| row.try_get(0))?.into_iter().collect())
}

fn on_conflict(relation: &Relation, columns: &[&TableColumn]) -> Result<String, AppError> {
    let keys = relation.key_columns()?;
    if keys.is_empty() {
        return Err(ErrorCode::RowNoKey.into());
    }
    let is_key = |column: &TableColumn| keys.iter().any(|key| key.identifier == column.identifier);
    if let Some(missing) = keys
        .iter()
        .find(|key| columns.iter().all(|c| c.identifier != key.identifier))
    {
        let message = format!("the file has no column \"{}\"", missing.column.name);
        return Err(AppError::with_message(ErrorCode::QueryFailed, message));
    }
    let changes: Vec<_> = columns
        .iter()
        .filter(|column| !is_key(column))
        .map(|column| format!("{0} = EXCLUDED.{0}", column.identifier))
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

fn rejected(error: &Error) -> AppError {
    let failure = while_querying(error);
    AppError {
        message: failure.message.is_some().then(|| describe(error)),
        ..failure
    }
}

async fn read_header(text: &mut Text<'_>) -> Result<Bytes, AppError> {
    let mut start = BytesMut::new();
    while header_end(&start).is_none()
        && let Some(chunk) = text.next().await?
    {
        start.extend_from_slice(&chunk);
        if start.len() > MAX_HEADER_BYTES && header_end(&start).is_none() {
            return Err(unreadable("the first line is too long to be a header"));
        }
    }
    Ok(start.freeze())
}

fn header_end(text: &[u8]) -> Option<usize> {
    let mut is_quoted = false;
    text.iter().position(|byte| {
        is_quoted ^= *byte == b'"';
        !is_quoted && matches!(byte, b'\n' | b'\r')
    })
}

fn header_names(text: &[u8], delimiter: char) -> Result<Vec<String>, AppError> {
    let line = &text[..header_end(text).unwrap_or(text.len())];
    let line = std::str::from_utf8(line).map_err(|_| unreadable("the text is not UTF-8"))?;
    let mut names = vec![String::new()];
    let mut is_quoted = false;
    let mut characters = line.chars().peekable();
    while let Some(character) = characters.next() {
        let name = names.last_mut().expect("there is always a name");
        match character {
            '"' if is_quoted && characters.next_if_eq(&'"').is_some() => name.push('"'),
            '"' => is_quoted = !is_quoted,
            _ if character == delimiter && !is_quoted => names.push(String::new()),
            _ => name.push(character),
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_names_in_a_header() {
        let cases: [(&str, char, &[&str]); 6] = [
            ("id,name\n1,2\n", ',', &["id", "name"]),
            ("id\tfull name\r\n1\t2", '\t', &["id", "full name"]),
            ("id", ',', &["id"]),
            (
                "\"a,b\",\"say \"\"hi\"\"\",c\n",
                ',',
                &["a,b", "say \"hi\"", "c"],
            ),
            ("\"two\nlines\",tên\n", ',', &["two\nlines", "tên"]),
            ("a,,\"\"\n", ',', &["a", "", ""]),
        ];

        for (text, delimiter, expected) in cases {
            let names = header_names(text.as_bytes(), delimiter).unwrap();
            assert_eq!(names, expected, "{text:?}");
        }
    }
}
