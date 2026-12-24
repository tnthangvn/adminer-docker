use std::time::{Duration, Instant};

use ig_core::{AppError, ColumnKind, ErrorCode, TextMatch, TextMatches};
use rusqlite::Connection;

use super::{
    browse::table_names,
    connection::{CONTAINS, within},
    errors::from_sqlite,
    relation::{Relation, TableColumn},
};

const TIME_LIMIT: Duration = Duration::from_secs(30);

pub fn find_text(connection: &Connection, text: &str, limit: u32) -> Result<TextMatches, AppError> {
    let deadline = Instant::now() + TIME_LIMIT;
    let text = text.to_lowercase();
    let mut found = TextMatches {
        matches: Vec::new(),
        skipped: Vec::new(),
    };
    for table in table_names(connection)? {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let matches = if remaining.is_zero() {
            Err(ErrorCode::QueryCancelled.into())
        } else {
            within(connection, remaining, || {
                search_one(connection, &table, &text, limit)
            })
        };
        match matches {
            Ok(matches) => found.matches.extend(matches),
            Err(AppError {
                code: ErrorCode::QueryFailed | ErrorCode::QueryCancelled,
                ..
            }) => found.skipped.push(table),
            Err(error) => return Err(error),
        }
    }
    Ok(found)
}

fn search_one(
    connection: &Connection,
    table: &str,
    text: &str,
    limit: u32,
) -> Result<Vec<TextMatch>, AppError> {
    let relation = Relation::find(connection, table)?;
    let holds_text =
        |column: &&TableColumn| matches!(column.column.kind, ColumnKind::Text | ColumnKind::Other);
    let columns: Vec<_> = relation.columns.iter().filter(holds_text).collect();
    if columns.is_empty() {
        return Ok(Vec::new());
    }
    let tests: Vec<_> = columns
        .iter()
        .map(|column| format!("{CONTAINS}({}, ?1)", column.identifier))
        .collect();
    let counts: Vec<_> = tests
        .iter()
        .map(|test| format!("count(*) FILTER (WHERE {test})"))
        .collect();
    let identifiers: Vec<_> = columns.iter().map(|c| c.identifier.as_str()).collect();
    let statement = format!(
        "SELECT {} FROM (SELECT {} FROM {} WHERE {} LIMIT {limit})",
        counts.join(", "),
        identifiers.join(", "),
        relation.path,
        tests.join(" OR ")
    );
    let counts = connection
        .query_row(&statement, [text], |row| {
            (0..columns.len()).map(|index| row.get(index)).collect()
        })
        .map_err(from_sqlite)?;
    let counts: Vec<i64> = counts;
    let matches = columns.iter().zip(counts).filter(|(_, count)| *count > 0);
    Ok(matches
        .map(|(column, count)| TextMatch {
            table: table.to_owned(),
            column: column.column.name.clone(),
            count,
        })
        .collect())
}
