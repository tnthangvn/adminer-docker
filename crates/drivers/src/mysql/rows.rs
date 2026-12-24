use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use ig_core::{
    Affected, AppError, CellInput, ErrorCode, Filter, InsertedRow, RowCells, RowCount, RowKey,
    RowPage, RowSearch, RowUpdate, RowValues, Sort, TablePath,
};
use mysql_async::Value;

use super::{
    column::TableColumn,
    condition::{Values, where_filters, where_keys},
    pool::Connection,
    relation::Relation,
};
use crate::common::{count_distinct, shorten};

const COUNT_TIME_LIMIT: Duration = Duration::from_secs(3);

pub async fn search(
    client: &mut Connection,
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
    let mut values = Vec::new();
    let filters = where_filters(&relation, &search.filters, Values::Bound(&mut values))?;
    let order = order_by(&relation, &search.sorts, &key_columns)?;
    let selected: Vec<_> = columns
        .iter()
        .map(|column| column.text_start(search.text_limit.saturating_add(1)))
        .chain(key_columns.iter().map(|column| column.text()))
        .collect();
    if selected.is_empty() {
        return Err(ErrorCode::RequestInvalid.into());
    }
    let statement = format!(
        "SELECT {} FROM {}{filters}{order} LIMIT {} OFFSET {}",
        selected.join(", "),
        relation.path,
        u64::from(search.limit) + 1,
        search.offset
    );

    let started = Instant::now();
    let mut rows = client.query_all(&statement, values).await?;
    let elapsed = started.elapsed();

    let limit = search.limit as usize;
    let has_more = rows.len() > limit;
    rows.truncate(limit);
    let text_limit = search.text_limit as usize;
    let mut keys = Vec::new();
    let mut cells = Vec::new();
    for mut row in rows {
        keys.push(read_key(row.split_off(columns.len()), &key_columns));
        let row = row.into_iter().map(|text| shorten(text, text_limit));
        cells.push(row.collect());
    }
    Ok(RowPage {
        columns: columns.iter().map(|c| c.column.name.clone()).collect(),
        rows: cells,
        keys: (!key_columns.is_empty()).then_some(keys),
        has_more,
        sql: written_search(&relation, search, &columns, &order)?,
        elapsed_ms: elapsed.as_millis().try_into().unwrap_or(u64::MAX),
    })
}

fn written_search(
    relation: &Relation,
    search: &RowSearch,
    columns: &[&TableColumn],
    order: &str,
) -> Result<String, AppError> {
    let selected = if search.columns.is_some() {
        let identifiers: Vec<_> = columns.iter().map(|c| c.identifier.as_str()).collect();
        identifiers.join(", ")
    } else {
        "*".to_owned()
    };
    let filters = where_filters(relation, &search.filters, Values::Written)?;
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
) -> Result<String, AppError> {
    let mut terms = Vec::new();
    for sort in sorts {
        let column = relation.column(&sort.column)?;
        let direction = if sort.descending { " DESC" } else { "" };
        terms.push(format!("{}{direction}", column.identifier));
    }
    for column in key_columns {
        if sorts.iter().all(|sort| sort.column != column.column.name) {
            terms.push(column.identifier.clone());
        }
    }
    Ok(if terms.is_empty() {
        String::new()
    } else {
        format!(" ORDER BY {}", terms.join(", "))
    })
}

fn read_key(texts: Vec<Option<String>>, columns: &[&TableColumn]) -> RowKey {
    let names = columns.iter().map(|column| column.column.name.clone());
    RowKey(names.zip(texts).collect())
}

pub async fn count(
    client: &mut Connection,
    table: TablePath<'_>,
    filters: &[Filter],
) -> Result<RowCount, AppError> {
    let relation = Relation::find(client, table).await?;
    let mut values = Vec::new();
    let filters = where_filters(&relation, filters, Values::Bound(&mut values))?;
    let source = format!("count(*) FROM {}{filters}", relation.path);

    let started = Instant::now();
    let statement = client.limited(COUNT_TIME_LIMIT, &source);
    match client.query::<1>(&statement, values.clone()).await {
        Ok(rows) => {
            let count = rows.into_iter().flatten().flatten().next();
            Ok(RowCount {
                count: count
                    .and_then(|count| count.parse().ok())
                    .ok_or(ErrorCode::Unexpected)?,
                exact: true,
            })
        }
        Err(error)
            if error.code == ErrorCode::QueryFailed && started.elapsed() >= COUNT_TIME_LIMIT =>
        {
            let explain = format!("EXPLAIN FORMAT=TRADITIONAL SELECT {source}");
            let plan = client.query_named(&explain, values).await?;
            Ok(RowCount {
                count: planned_rows(&plan),
                exact: false,
            })
        }
        Err(error) => Err(error),
    }
}

fn planned_rows(plan: &[std::collections::HashMap<String, String>]) -> i64 {
    let number = |step: &std::collections::HashMap<String, String>, name: &str| {
        step.get(name).and_then(|text| text.parse::<f64>().ok())
    };
    let outer = plan.first().and_then(|step| step.get("id"));
    let steps = plan.iter().filter(|step| step.get("id") == outer);
    let rows = steps.map(|step| {
        number(step, "rows").unwrap_or(1.0) * number(step, "filtered").unwrap_or(100.0) / 100.0
    });
    rows.product::<f64>().round() as i64
}

pub async fn get(
    client: &mut Connection,
    table: TablePath<'_>,
    key: &RowKey,
) -> Result<RowCells, AppError> {
    let relation = Relation::find(client, table).await?;
    let columns: Vec<_> = relation.columns.iter().collect();
    let keys = std::slice::from_ref(key);
    let rows = select_by_key(client, &relation, &columns, keys, "").await?;
    let cells = rows.into_iter().next().ok_or(ErrorCode::RowNotFound)?;
    Ok(RowCells {
        cells: cells
            .into_iter()
            .map(|text| shorten(text, usize::MAX))
            .collect(),
    })
}

async fn select_by_key(
    client: &mut Connection,
    relation: &Relation,
    columns: &[&TableColumn],
    keys: &[RowKey],
    lock: &str,
) -> Result<Vec<Vec<Option<String>>>, AppError> {
    let mut values = Vec::new();
    let condition = where_keys(relation, keys, &mut values)?;
    let selected: Vec<_> = columns.iter().map(|column| column.text()).collect();
    let statement = format!(
        "SELECT {} FROM {}{condition}{lock}",
        selected.join(", "),
        relation.path
    );
    client.query_all(&statement, values).await
}

pub async fn insert(
    client: &mut Connection,
    table: TablePath<'_>,
    row: &RowValues,
) -> Result<InsertedRow, AppError> {
    let relation = Relation::find(client, table).await?;
    let mut values = Vec::new();
    let mut identifiers = Vec::new();
    let mut inputs = Vec::new();
    for (name, value) in row {
        let column = relation.column(name)?;
        identifiers.push(column.identifier.as_str());
        inputs.push(input(value, column, &mut values)?);
    }
    let statement = format!(
        "INSERT INTO {} ({}) VALUES ({})",
        relation.path,
        identifiers.join(", "),
        inputs.join(", ")
    );
    client.execute(&statement, values).await?;

    let key_columns = relation.key_columns()?;
    let generated = client.last_insert_id();
    let mut key = BTreeMap::new();
    for column in &key_columns {
        let name = &column.column.name;
        let text = match row.get(name) {
            _ if column.is_auto_increment && generated.is_some() => {
                generated.map(|id| id.to_string())
            }
            Some(CellInput::Value { text }) => Some(text.clone()),
            _ => None,
        };
        let Some(text) = text else {
            return Ok(InsertedRow { key: None });
        };
        key.insert(name.clone(), Some(text));
    }
    if key.is_empty() {
        return Ok(InsertedRow { key: None });
    }
    let found = select_by_key(client, &relation, &key_columns, &[RowKey(key)], "").await?;
    Ok(InsertedRow {
        key: found
            .into_iter()
            .next()
            .map(|texts| read_key(texts, &key_columns)),
    })
}

fn input(
    value: &CellInput,
    column: &TableColumn,
    values: &mut Vec<Value>,
) -> Result<String, AppError> {
    Ok(match value {
        CellInput::Null => "NULL".to_owned(),
        CellInput::Default => "DEFAULT".to_owned(),
        CellInput::Value { text } => column.bind(text, &mut Values::Bound(values))?,
        CellInput::Expression { sql } => format!("(\n{sql}\n)"),
    })
}

pub async fn update(
    client: &mut Connection,
    table: TablePath<'_>,
    update: &RowUpdate,
) -> Result<Affected, AppError> {
    let relation = Relation::find(client, table).await?;
    match &update.original {
        Some(original) => require_unchanged(client, &relation, &update.keys, original).await?,
        None => require_every_row(client, &relation, &update.keys).await?,
    }
    let mut values = Vec::new();
    let mut assignments = Vec::new();
    for (name, value) in &update.values {
        let column = relation.column(name)?;
        let value = input(value, column, &mut values)?;
        assignments.push(format!("{} = {value}", column.identifier));
    }
    if assignments.is_empty() {
        return Err(ErrorCode::RequestInvalid.into());
    }
    let keys = where_keys(&relation, &update.keys, &mut values)?;
    let statement = format!(
        "UPDATE {} SET {}{keys}",
        relation.path,
        assignments.join(", ")
    );
    change_every_row(client, &statement, values, &update.keys).await
}

async fn require_unchanged(
    client: &mut Connection,
    relation: &Relation,
    keys: &[RowKey],
    original: &BTreeMap<String, Option<String>>,
) -> Result<(), AppError> {
    let mut columns = relation.key_columns()?;
    let key_width = columns.len();
    for name in original.keys() {
        columns.push(relation.column(name)?);
    }
    let rows = select_by_key(client, relation, &columns, keys, " FOR UPDATE").await?;
    if rows.len() as u64 != count_distinct(keys) {
        return Err(ErrorCode::RowNotFound.into());
    }
    if rows
        .iter()
        .any(|row| !row[key_width..].iter().eq(original.values()))
    {
        return Err(ErrorCode::RowChanged.into());
    }
    Ok(())
}

pub async fn delete(
    client: &mut Connection,
    table: TablePath<'_>,
    keys: &[RowKey],
) -> Result<Affected, AppError> {
    let relation = Relation::find(client, table).await?;
    require_every_row(client, &relation, keys).await?;
    let mut values = Vec::new();
    let condition = where_keys(&relation, keys, &mut values)?;
    let statement = format!("DELETE FROM {}{condition}", relation.path);
    change_every_row(client, &statement, values, keys).await
}

async fn require_every_row(
    client: &mut Connection,
    relation: &Relation,
    keys: &[RowKey],
) -> Result<(), AppError> {
    let wanted = count_distinct(keys);
    if wanted < 2 {
        return Ok(());
    }
    let mut values = Vec::new();
    let condition = where_keys(relation, keys, &mut values)?;
    let statement = format!("SELECT count(*) FROM {}{condition}", relation.path);
    let found = client.query::<1>(&statement, values).await?;
    if found == [[Some(wanted.to_string())]] {
        Ok(())
    } else {
        Err(ErrorCode::RowNotFound.into())
    }
}

async fn change_every_row(
    client: &mut Connection,
    statement: &str,
    values: Vec<Value>,
    keys: &[RowKey],
) -> Result<Affected, AppError> {
    let affected = client.execute(statement, values).await?;
    if affected != count_distinct(keys) {
        return Err(ErrorCode::RowNotFound.into());
    }
    Ok(Affected { affected })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiplies_the_outer_steps_of_a_plan() {
        let step = |id: &str, rows: &str, filtered: &str| {
            [("id", id), ("rows", rows), ("filtered", filtered)]
                .into_iter()
                .map(|(name, text)| (name.to_owned(), text.to_owned()))
                .collect()
        };

        let plan = [
            step("1", "1000", "50.00"),
            step("1", "3", "100.00"),
            step("2", "9", "100.00"),
        ];
        assert_eq!(planned_rows(&plan), 1500);
    }
}
