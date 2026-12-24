use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use ig_core::{AppError, ErrorCode, TextMatch, TextMatches};
use tokio::time::Instant;
use tokio_postgres::{Client, types::Type};

use super::{browse::collect, condition::contains_pattern, errors::while_querying, pool::Pool};

const TIME_LIMIT: Duration = Duration::from_secs(30);

const TEXT_COLUMNS: &str = "\
SELECT c.relname,
    quote_ident(n.nspname) || '.' || quote_ident(c.relname) AS path,
    array_agg(a.attname::text ORDER BY a.attnum) AS columns,
    array_agg(quote_ident(a.attname) ORDER BY a.attnum) AS identifiers
FROM pg_class c
JOIN pg_namespace n ON n.oid = c.relnamespace
JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped
JOIN pg_type t ON t.oid = a.atttypid
WHERE n.nspname = $1 AND c.relkind IN ('r', 'p', 'm', 'f') AND NOT c.relispartition
    AND t.typcategory = 'S'
GROUP BY n.nspname, c.relname
ORDER BY c.relname DESC";

struct Source {
    table: String,
    path: String,
    columns: Vec<String>,
    identifiers: Vec<String>,
}

pub async fn find_text(
    pool: &Arc<Pool>,
    schema: &str,
    text: &str,
    limit: u32,
) -> Result<TextMatches, AppError> {
    let deadline = Instant::now() + TIME_LIMIT;
    let lease = pool.begin().await?;
    let sources = text_columns(&lease, schema).await;
    let sources = Mutex::new(lease.finish(sources).await?);
    let pattern = contains_pattern(text);
    let worker = || search_all(pool, &sources, &pattern, limit, deadline);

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

async fn text_columns(client: &Client, schema: &str) -> Result<Vec<Source>, AppError> {
    let rows = client
        .query_typed(TEXT_COLUMNS, &[(&schema, Type::TEXT)])
        .await
        .map_err(|error| while_querying(&error))?;
    collect(&rows, |row| {
        Ok(Source {
            table: row.try_get("relname")?,
            path: row.try_get("path")?,
            columns: row.try_get("columns")?,
            identifiers: row.try_get("identifiers")?,
        })
    })
}

async fn search_all(
    pool: &Arc<Pool>,
    sources: &Mutex<Vec<Source>>,
    pattern: &str,
    limit: u32,
    deadline: Instant,
) -> Result<TextMatches, AppError> {
    let mut found = TextMatches {
        matches: Vec::new(),
        skipped: Vec::new(),
    };
    let next = || {
        let mut sources = sources.lock().unwrap_or_else(PoisonError::into_inner);
        sources.pop()
    };
    while let Some(source) = next() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.as_millis() == 0 {
            found.skipped.push(source.table);
            continue;
        }
        let lease = pool.begin().await?;
        let matches = search_one(&lease, &source, pattern, limit, remaining).await;
        match lease.finish(matches).await {
            Ok(matches) => found.matches.extend(matches),
            Err(error) if error.code == ErrorCode::QueryFailed => found.skipped.push(source.table),
            Err(error) => return Err(error),
        }
    }
    Ok(found)
}

async fn search_one(
    client: &Client,
    source: &Source,
    pattern: &str,
    limit: u32,
    remaining: Duration,
) -> Result<Vec<TextMatch>, AppError> {
    let timeout = format!("SET LOCAL statement_timeout = {}", remaining.as_millis());
    client
        .batch_execute(&timeout)
        .await
        .map_err(|error| while_querying(&error))?;
    let tests: Vec<_> = source
        .identifiers
        .iter()
        .map(|identifier| format!("{identifier}::text ILIKE $1"))
        .collect();
    let counts: Vec<_> = tests
        .iter()
        .map(|test| format!("count(*) FILTER (WHERE {test})"))
        .collect();
    let statement = format!(
        "SELECT {} FROM (SELECT {} FROM {} WHERE {} LIMIT {limit}) AS found",
        counts.join(", "),
        source.identifiers.join(", "),
        source.path,
        tests.join(" OR ")
    );
    let row = client
        .query_typed_one(&statement, &[(&pattern, Type::TEXT)])
        .await
        .map_err(|error| while_querying(&error))?;
    let counted = source.columns.iter().enumerate().map(|(index, column)| {
        let count = row.try_get(index)?;
        Ok(TextMatch {
            table: source.table.clone(),
            column: column.clone(),
            count,
        })
    });
    let mut matches = counted
        .collect::<Result<Vec<_>, tokio_postgres::Error>>()
        .map_err(|error| while_querying(&error))?;
    matches.retain(|found| found.count > 0);
    Ok(matches)
}
