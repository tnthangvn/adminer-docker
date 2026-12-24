use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use ig_core::{AppError, ErrorCode, TablePath, TextMatch, TextMatches};
use tokio::time::Instant;

use super::{
    column::{TableColumn, columns},
    condition::contains,
    pool::{Connection, Pool},
    value::quote,
};

const TIME_LIMIT: Duration = Duration::from_secs(30);

const TEXT_TABLES: &str = "\
SELECT DISTINCT c.TABLE_NAME
FROM information_schema.TABLES t
JOIN information_schema.COLUMNS c
    ON c.TABLE_SCHEMA = t.TABLE_SCHEMA AND c.TABLE_NAME = t.TABLE_NAME
WHERE t.TABLE_SCHEMA = ? AND t.TABLE_TYPE IN ('BASE TABLE', 'SYSTEM VERSIONED')
    AND c.DATA_TYPE IN ('char', 'varchar', 'tinytext', 'text', 'mediumtext', 'longtext')
ORDER BY c.TABLE_NAME DESC";

pub async fn find_text(
    pool: &Arc<Pool>,
    database: &str,
    text: &str,
    limit: u32,
) -> Result<TextMatches, AppError> {
    let deadline = Instant::now() + TIME_LIMIT;
    let mut lease = pool.begin().await?;
    let tables = lease.query::<1>(TEXT_TABLES, vec![database.into()]).await;
    let tables = lease.finish(tables).await?.into_iter().flatten().flatten();
    let tables = Mutex::new(tables.collect());
    let worker = || search_all(pool, &tables, database, text, limit, deadline);

    let (first, second, third) = tokio::try_join!(worker(), worker(), worker())?;

    let mut matches = Vec::new();
    let mut skipped = Vec::new();
    for found in [first, second, third] {
        matches.extend(found.matches);
        skipped.extend(found.skipped);
    }
    matches.sort_by(|a, b| a.table.cmp(&b.table));
    skipped.sort();
    Ok(TextMatches { matches, skipped })
}

async fn search_all(
    pool: &Arc<Pool>,
    tables: &Mutex<Vec<String>>,
    database: &str,
    text: &str,
    limit: u32,
    deadline: Instant,
) -> Result<TextMatches, AppError> {
    let mut found = TextMatches {
        matches: Vec::new(),
        skipped: Vec::new(),
    };
    let next = || {
        let mut tables = tables.lock().unwrap_or_else(PoisonError::into_inner);
        tables.pop()
    };
    while let Some(table) = next() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.as_millis() == 0 {
            found.skipped.push(table);
            continue;
        }
        let path = TablePath {
            database,
            schema: super::SCHEMA,
            table: &table,
        };
        let mut lease = pool.begin().await?;
        let matches = search_one(&mut lease, path, text, limit, remaining).await;
        match lease.finish(matches).await {
            Ok(matches) => found.matches.extend(matches),
            Err(error) if error.code == ErrorCode::QueryFailed => found.skipped.push(table),
            Err(error) => return Err(error),
        }
    }
    Ok(found)
}

async fn search_one(
    client: &mut Connection,
    path: TablePath<'_>,
    text: &str,
    limit: u32,
    remaining: Duration,
) -> Result<Vec<TextMatch>, AppError> {
    let Some((_, columns)) = columns(client, path).await? else {
        return Ok(Vec::new());
    };
    let columns: Vec<_> = columns.iter().filter(|column| column.is_text()).collect();
    if columns.is_empty() {
        return Ok(Vec::new());
    }
    let (tests, mut values): (Vec<_>, Vec<_>) =
        columns.iter().map(|column| contains(column, text)).unzip();
    values.extend(values.clone());
    let sums: Vec<_> = tests
        .iter()
        .map(|test| format!("CAST(COALESCE(SUM({test}), 0) AS CHAR)"))
        .collect();
    let identifiers: Vec<_> = columns.iter().map(|c| c.identifier.as_str()).collect();
    let selection = format!(
        "{} FROM (SELECT {} FROM {}.{} WHERE {} LIMIT {limit}) AS found",
        sums.join(", "),
        identifiers.join(", "),
        quote(path.database),
        quote(path.table),
        tests.join(" OR ")
    );
    let statement = client.limited(remaining, &selection);
    let rows = client.query_all(&statement, values).await?;
    let counts = rows.into_iter().flatten();
    let matches = columns.iter().zip(counts).filter_map(|(column, count)| {
        let count = count?.parse().ok().filter(|count| *count > 0)?;
        Some(matched(path.table, column, count))
    });
    Ok(matches.collect())
}

fn matched(table: &str, column: &TableColumn, count: i64) -> TextMatch {
    TextMatch {
        table: table.to_owned(),
        column: column.column.name.clone(),
        count,
    }
}
