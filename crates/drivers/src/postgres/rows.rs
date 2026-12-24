use std::{collections::BTreeMap, time::Instant};

use ig_core::{
    Affected, AppError, Cell, CellInput, ErrorCode, Filter, InsertedRow, RowCells, RowCount,
    RowKey, RowPage, RowSearch, RowUpdate, RowValues, Sort, TablePath,
};
use tokio_postgres::{Client, Error, Row, error::SqlState};

use super::{
    browse::collect,
    column::TableColumn,
    condition::{Params, Values, count_distinct, where_filters, where_keys},
    errors::while_querying,
    relation::Relation,
};

const COUNT_TIMEOUT: &str = "SET LOCAL statement_timeout = '3s'";

pub async fn search(
    client: &Client,
    table: TablePath<'_>,
    search: &RowSearch,
) -> Result<RowPage, AppError> {
    let relation = Relation::find(client, table).await?;
    let columns = match &search.columns {
        Some(names) => names
            .iter()
            .map(|name| relation.column(name))
            .collect::<Result<Vec<_>, _>>()?,
        None => relation.columns.iter().collect(),
    };
    let key_columns = relation.key_columns()?;
    let mut params = Params::default();
    let filters = where_filters(&relation, &search.filters, Values::Bound(&mut params))?;
    let order = order_by(&relation, &search.sorts, &key_columns, "row.")?;
    let selected: Vec<_> = columns
        .iter()
        .map(|column| column.text_start(search.text_limit.saturating_add(1)))
        .chain(key_columns.iter().map(|column| column.text()))
        .collect();
    let statement = format!(
        "SELECT {} FROM {} AS row{filters}{order} LIMIT {} OFFSET {}",
        selected.join(", "),
        relation.path,
        u64::from(search.limit) + 1,
        search.offset
    );

    let started = Instant::now();
    let rows = client
        .query_typed(&statement, &params.as_typed())
        .await
        .map_err(|error| while_querying(&error))?;
    let elapsed = started.elapsed();

    let limit = search.limit as usize;
    let page = &rows[..rows.len().min(limit)];
    let text_limit = search.text_limit as usize;
    let cells = collect(page, |row| {
        (0..columns.len())
            .map(|index| Ok(shorten(row.try_get(index)?, text_limit)))
            .collect()
    })?;
    let keys = collect(page, |row| read_key(row, columns.len(), &key_columns))?;
    Ok(RowPage {
        columns: columns.iter().map(|c| c.column.name.clone()).collect(),
        rows: cells,
        keys: (!key_columns.is_empty()).then_some(keys),
        has_more: rows.len() > limit,
        sql: written_search(&relation, search, &columns, &key_columns)?,
        elapsed_ms: elapsed.as_millis().try_into().unwrap_or(u64::MAX),
    })
}

fn written_search(
    relation: &Relation,
    search: &RowSearch,
    columns: &[&TableColumn],
    key_columns: &[&TableColumn],
) -> Result<String, AppError> {
    let selected = if search.columns.is_some() {
        let identifiers: Vec<_> = columns.iter().map(|c| c.identifier.as_str()).collect();
        identifiers.join(", ")
    } else {
        "*".to_owned()
    };
    let filters = where_filters(relation, &search.filters, Values::Written)?;
    let order = order_by(relation, &search.sorts, key_columns, "")?;
    let offset = match search.offset {
        0 => String::new(),
        offset => format!(" OFFSET {offset}"),
    };
    Ok(format!(
        "SELECT {selected} FROM {}{filters}{order} LIMIT {}{offset}",
        relation.path, search.limit
    ))
}

fn order_by(
    relation: &Relation,
    sorts: &[Sort],
    key_columns: &[&TableColumn],
    prefix: &str,
) -> Result<String, AppError> {
    let mut terms = Vec::new();
    for sort in sorts {
        let (operand, _) = relation.column(&sort.column)?.operand();
        let direction = if sort.descending { " DESC" } else { "" };
        terms.push(format!("{prefix}{operand}{direction}"));
    }
    for column in key_columns {
        if sorts.iter().all(|sort| sort.column != column.column.name) {
            terms.push(format!("{prefix}{}", column.identifier));
        }
    }
    Ok(if terms.is_empty() {
        String::new()
    } else {
        format!(" ORDER BY {}", terms.join(", "))
    })
}

fn shorten(text: Option<String>, limit: usize) -> Option<Cell> {
    text.map(|mut text| {
        let end = text.char_indices().nth(limit).map(|(index, _)| index);
        text.truncate(end.unwrap_or(text.len()));
        Cell {
            text,
            truncated: end.is_some(),
        }
    })
}

fn read_key(row: &Row, start: usize, columns: &[&TableColumn]) -> Result<RowKey, Error> {
    let mut key = BTreeMap::new();
    for (index, column) in columns.iter().enumerate() {
        key.insert(column.column.name.clone(), row.try_get(start + index)?);
    }
    Ok(RowKey(key))
}

pub async fn count(
    client: &Client,
    table: TablePath<'_>,
    filters: &[Filter],
) -> Result<RowCount, AppError> {
    let relation = Relation::find(client, table).await?;
    let mut params = Params::default();
    let filters = where_filters(&relation, filters, Values::Bound(&mut params))?;
    let source = format!("FROM {} AS row{filters}", relation.path);

    let plan = client
        .query_typed(&format!("EXPLAIN SELECT {source}"), &params.as_typed())
        .await
        .map_err(|error| while_querying(&error))?;
    client
        .batch_execute(COUNT_TIMEOUT)
        .await
        .map_err(|error| while_querying(&error))?;
    let counted = client
        .query_typed_one(&format!("SELECT count(*) {source}"), &params.as_typed())
        .await;
    match counted {
        Ok(row) => Ok(RowCount {
            count: row.get(0),
            exact: true,
        }),
        Err(error) if error.code() == Some(&SqlState::QUERY_CANCELED) => Ok(RowCount {
            count: planned_rows(plan[0].get(0)).ok_or(ErrorCode::Unexpected)?,
            exact: false,
        }),
        Err(error) => Err(while_querying(&error)),
    }
}

fn planned_rows(plan: &str) -> Option<i64> {
    let (_, rest) = plan.rsplit_once(" rows=")?;
    rest.split(' ').next()?.parse().ok()
}

pub async fn get(
    client: &Client,
    table: TablePath<'_>,
    key: &RowKey,
) -> Result<RowCells, AppError> {
    let relation = Relation::find(client, table).await?;
    let mut params = Params::default();
    let keys = where_keys(&relation, std::slice::from_ref(key), &mut params)?;
    let selected: Vec<_> = relation.columns.iter().map(TableColumn::text).collect();
    let statement = format!(
        "SELECT {} FROM {}{keys}",
        selected.join(", "),
        relation.path
    );
    let rows = client
        .query_typed(&statement, &params.as_typed())
        .await
        .map_err(|error| while_querying(&error))?;
    let cells = collect(&rows, |row| {
        (0..relation.columns.len())
            .map(|index| Ok(shorten(row.try_get(index)?, usize::MAX)))
            .collect()
    })?;
    let cells = cells.into_iter().next().ok_or(ErrorCode::RowNotFound)?;
    Ok(RowCells { cells })
}

pub async fn insert(
    client: &Client,
    table: TablePath<'_>,
    values: &RowValues,
) -> Result<InsertedRow, AppError> {
    let relation = Relation::find(client, table).await?;
    let key_columns = relation.key_columns()?;
    let mut params = Params::default();
    let mut identifiers = Vec::new();
    let mut inputs = Vec::new();
    for (name, value) in values {
        let column = relation.column(name)?;
        identifiers.push(column.identifier.as_str());
        inputs.push(input(value, column, &mut params));
    }
    let row = if values.is_empty() {
        "DEFAULT VALUES".to_owned()
    } else {
        format!(
            "({}) VALUES ({})",
            identifiers.join(", "),
            inputs.join(", ")
        )
    };
    let key_texts: Vec<_> = key_columns.iter().map(|column| column.text()).collect();
    let returning = if key_texts.is_empty() {
        String::new()
    } else {
        format!(" RETURNING {}", key_texts.join(", "))
    };
    let statement = format!("INSERT INTO {} {row}{returning}", relation.path);
    let rows = client
        .query_typed(&statement, &params.as_typed())
        .await
        .map_err(|error| while_querying(&error))?;
    let keys = collect(&rows, |row| read_key(row, 0, &key_columns))?;
    Ok(InsertedRow {
        key: keys.into_iter().next(),
    })
}

fn input(value: &CellInput, column: &TableColumn, params: &mut Params) -> String {
    match value {
        CellInput::Null => "NULL".to_owned(),
        CellInput::Default => "DEFAULT".to_owned(),
        CellInput::Value { text } => params.add(Some(text), &column.base_type),
        CellInput::Expression { sql } => format!("(\n{sql}\n)"),
    }
}

pub async fn update(
    client: &Client,
    table: TablePath<'_>,
    update: &RowUpdate,
) -> Result<Affected, AppError> {
    let relation = Relation::find(client, table).await?;
    if let Some(original) = &update.original {
        require_unchanged(client, &relation, &update.keys, original).await?;
    }
    let mut params = Params::default();
    let keys = where_keys(&relation, &update.keys, &mut params)?;
    let mut assignments = Vec::new();
    for (name, value) in &update.values {
        let column = relation.column(name)?;
        let value = input(value, column, &mut params);
        assignments.push(format!("{} = {value}", column.identifier));
    }
    if assignments.is_empty() {
        return Err(ErrorCode::RequestInvalid.into());
    }
    let statement = format!(
        "UPDATE {} SET {}{keys}",
        relation.path,
        assignments.join(", ")
    );
    change_every_row(client, &statement, &params, &update.keys).await
}

async fn require_unchanged(
    client: &Client,
    relation: &Relation,
    keys: &[RowKey],
    original: &BTreeMap<String, Option<String>>,
) -> Result<(), AppError> {
    let mut params = Params::default();
    let locked = where_keys(relation, keys, &mut params)?;
    let mut comparisons = vec!["true".to_owned()];
    for (name, text) in original {
        let current = relation.column(name)?.text();
        let original = params.add(text.as_deref(), "text");
        comparisons.push(format!("{current} IS NOT DISTINCT FROM {original}"));
    }
    let statement = format!(
        "SELECT count(*), count(*) FILTER (WHERE is_same)
        FROM (SELECT {} AS is_same FROM {}{locked} FOR UPDATE) AS found",
        comparisons.join(" AND "),
        relation.path
    );
    let row = client
        .query_typed_one(&statement, &params.as_typed())
        .await
        .map_err(|error| while_querying(&error))?;
    let (found, same): (i64, i64) = (row.get(0), row.get(1));
    if found.unsigned_abs() != count_distinct(keys) {
        return Err(ErrorCode::RowNotFound.into());
    }
    if same != found {
        return Err(ErrorCode::RowChanged.into());
    }
    Ok(())
}

pub async fn delete(
    client: &Client,
    table: TablePath<'_>,
    keys: &[RowKey],
) -> Result<Affected, AppError> {
    let relation = Relation::find(client, table).await?;
    let mut params = Params::default();
    let condition = where_keys(&relation, keys, &mut params)?;
    let statement = format!("DELETE FROM {}{condition}", relation.path);
    change_every_row(client, &statement, &params, keys).await
}

async fn change_every_row(
    client: &Client,
    statement: &str,
    params: &Params,
    keys: &[RowKey],
) -> Result<Affected, AppError> {
    let affected = client
        .execute_typed(statement, &params.as_typed())
        .await
        .map_err(|error| while_querying(&error))?;
    if affected != count_distinct(keys) {
        return Err(ErrorCode::RowNotFound.into());
    }
    Ok(Affected { affected })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortens_by_character() {
        let cell = |text: &str, truncated| {
            Some(Cell {
                text: text.to_owned(),
                truncated,
            })
        };

        assert_eq!(shorten(None, 2), None);
        assert_eq!(shorten(Some(String::new()), 2), cell("", false));
        assert_eq!(shorten(Some("đủ".to_owned()), 2), cell("đủ", false));
        assert_eq!(shorten(Some("đủ rồi".to_owned()), 2), cell("đủ", true));
    }

    #[test]
    fn reads_the_estimate_of_a_plan() {
        let plan = "Seq Scan on \"a rows=5 b\"  (cost=0.00..35.50 rows=2550 width=0)";

        assert_eq!(planned_rows(plan), Some(2550));
        assert_eq!(planned_rows("Result"), None);
    }
}
