use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

use ig_core::{
    Affected, AppError, CellInput, ColumnKind, ErrorCode, Filter, InsertedRow, RowCells, RowCount,
    RowKey, RowPage, RowSearch, RowUpdate, RowValues, Sort,
};
use rusqlite::{Connection, OptionalExtension, Row, params_from_iter, types::Value};

use super::{
    condition::{Values, bind, where_filters, where_key},
    connection::within,
    errors::from_sqlite,
    relation::{Relation, TableColumn},
    value::{Affinity, display, read_blob, read_boolean, read_infinity, read_written_number},
};

const COUNT_TIME_LIMIT: Duration = Duration::from_secs(3);

pub fn search(
    connection: &Connection,
    table: &str,
    search: &RowSearch,
) -> Result<RowPage, AppError> {
    let relation = Relation::find(connection, table)?;
    let columns = match &search.columns {
        Some(names) => names
            .iter()
            .map(|name| relation.column(name))
            .collect::<Result<Vec<_>, _>>()?,
        None => relation.columns.iter().collect(),
    };
    let mut params = Vec::new();
    let filters = where_filters(&relation, &search.filters, Values::Bound(&mut params))?;
    let order = order_by(&relation, &search.sorts)?;
    let selected = identifiers(columns.iter().copied().chain(&relation.key));
    let selected = if selected.is_empty() {
        "NULL"
    } else {
        &selected
    };
    let limit = search.limit as usize;
    let statement = format!(
        "SELECT {selected} FROM {}{filters}{order} LIMIT {} OFFSET {}",
        relation.path,
        limit + 1,
        search.offset
    );

    let started = Instant::now();
    let text_limit = search.text_limit as usize;
    let mut cells = Vec::new();
    let mut keys = Vec::new();
    let mut has_more = false;
    let mut statement = connection.prepare(&statement).map_err(from_sqlite)?;
    let mut rows = statement
        .query(params_from_iter(params))
        .map_err(from_sqlite)?;
    while let Some(row) = rows.next().map_err(from_sqlite)? {
        if cells.len() == limit {
            has_more = true;
            break;
        }
        let read = |(index, column): (usize, &&TableColumn)| {
            Ok(display(row.get_ref(index)?, column.column.kind, text_limit))
        };
        let row_cells: rusqlite::Result<_> = columns.iter().enumerate().map(read).collect();
        cells.push(row_cells.map_err(from_sqlite)?);
        keys.push(read_key(row, columns.len(), &relation.key).map_err(from_sqlite)?);
    }
    let elapsed = started.elapsed();

    Ok(RowPage {
        columns: columns.iter().map(|c| c.column.name.clone()).collect(),
        rows: cells,
        keys: (!relation.key.is_empty()).then_some(keys),
        has_more,
        sql: written_search(&relation, search, &columns)?,
        elapsed_ms: elapsed.as_millis().try_into().unwrap_or(u64::MAX),
    })
}

fn identifiers<'a>(columns: impl Iterator<Item = &'a TableColumn>) -> String {
    let identifiers: Vec<_> = columns.map(|column| column.identifier.as_str()).collect();
    identifiers.join(", ")
}

fn written_search(
    relation: &Relation,
    search: &RowSearch,
    columns: &[&TableColumn],
) -> Result<String, AppError> {
    let selected = if search.columns.is_some() {
        identifiers(columns.iter().copied())
    } else {
        "*".to_owned()
    };
    let filters = where_filters(relation, &search.filters, Values::Written)?;
    let order = order_by(relation, &search.sorts)?;
    let offset = match search.offset {
        0 => String::new(),
        offset => format!(" OFFSET {offset}"),
    };
    Ok(format!(
        "SELECT {selected} FROM {}{filters}{order} LIMIT {}{offset}",
        relation.path, search.limit
    ))
}

fn order_by(relation: &Relation, sorts: &[Sort]) -> Result<String, AppError> {
    let mut terms = Vec::new();
    for sort in sorts {
        let direction = if sort.descending { " DESC" } else { "" };
        let column = relation.column(&sort.column)?;
        terms.push(format!("{}{direction}", column.identifier));
    }
    for column in &relation.key {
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

fn read_key(row: &Row<'_>, start: usize, columns: &[TableColumn]) -> rusqlite::Result<RowKey> {
    let mut key = BTreeMap::new();
    for (index, column) in columns.iter().enumerate() {
        let cell = display(row.get_ref(start + index)?, column.column.kind, usize::MAX);
        key.insert(column.column.name.clone(), cell.map(|cell| cell.text));
    }
    Ok(RowKey(key))
}

pub fn count(
    connection: &Connection,
    table: &str,
    filters: &[Filter],
) -> Result<RowCount, AppError> {
    let relation = Relation::find(connection, table)?;
    let estimate = relation
        .rowid
        .filter(|_| filters.is_empty() && !relation.is_virtual);
    let mut params = Vec::new();
    let filters = where_filters(&relation, filters, Values::Bound(&mut params))?;
    let source = format!("FROM {}{filters}", relation.path);
    let ask = |statement: &str| connection.query_row(statement, [], |row| row.get(0));

    let mut found = 0;
    let counted = within(connection, COUNT_TIME_LIMIT, || {
        if estimate.is_some() {
            found = ask(&format!("SELECT count(*) {source}"))?;
            return Ok(());
        }
        let mut statement = connection.prepare(&format!("SELECT 1 {source}"))?;
        let mut rows = statement.query(params_from_iter(params))?;
        while rows.next()?.is_some() {
            found += 1;
        }
        Ok(())
    });
    let exact = match counted.map_err(from_sqlite) {
        Ok(()) => true,
        Err(error) if error.code == ErrorCode::QueryCancelled => false,
        Err(error) => return Err(error),
    };
    if let Some(rowid) = estimate.filter(|_| !exact) {
        found = ask(&format!("SELECT max({rowid}) {source}")).map_err(from_sqlite)?;
    }
    Ok(RowCount {
        count: found,
        exact,
    })
}

pub fn get(
    connection: &Connection,
    table: &str,
    key: &RowKey,
    binary_limit: usize,
) -> Result<RowCells, AppError> {
    let relation = Relation::find(connection, table)?;
    let columns: Vec<_> = relation.columns.iter().collect();
    let texts = read_row(connection, &relation, key, &columns, binary_limit)?;
    Ok(RowCells { cells: texts })
}

fn read_row(
    connection: &Connection,
    relation: &Relation,
    key: &RowKey,
    columns: &[&TableColumn],
    binary_limit: usize,
) -> Result<Vec<Option<ig_core::Cell>>, AppError> {
    let mut params = Vec::new();
    let condition = where_key(relation, key, &mut params)?;
    let selected = identifiers(columns.iter().copied());
    let selected = if selected.is_empty() {
        "NULL"
    } else {
        &selected
    };
    let statement = format!("SELECT {selected} FROM {}{condition}", relation.path);
    let mut statement = connection.prepare(&statement).map_err(from_sqlite)?;
    let mut rows = statement
        .query(params_from_iter(params))
        .map_err(from_sqlite)?;
    let row = rows.next().map_err(from_sqlite)?;
    let row = row.ok_or(ErrorCode::RowNotFound)?;
    let cells = columns.iter().enumerate().map(|(index, column)| {
        let value = row.get_ref(index)?;
        let limit = match column.column.kind {
            ColumnKind::Binary => binary_limit,
            _ => usize::MAX,
        };
        Ok(display(value, column.column.kind, limit))
    });
    let cells = cells
        .collect::<rusqlite::Result<_>>()
        .map_err(from_sqlite)?;
    if rows.next().map_err(from_sqlite)?.is_some() {
        return Err(ErrorCode::RowNotFound.into());
    }
    Ok(cells)
}

pub fn insert(
    connection: &Connection,
    table: &str,
    values: &RowValues,
) -> Result<InsertedRow, AppError> {
    let relation = Relation::find(connection, table)?;
    let mut params = Vec::new();
    let mut names = Vec::new();
    let mut inputs = Vec::new();
    for (name, value) in values {
        let column = relation.column(name)?;
        let input = match value {
            CellInput::Default => continue,
            CellInput::Null => "NULL".to_owned(),
            CellInput::Value { text } => bind(&mut params, new_value(text, column)),
            CellInput::Expression { sql } => format!("(\n{sql}\n)"),
        };
        names.push(column.identifier.as_str());
        inputs.push(input);
    }
    let row = if names.is_empty() {
        "DEFAULT VALUES".to_owned()
    } else {
        format!("({}) VALUES ({})", names.join(", "), inputs.join(", "))
    };
    let statement = format!("INSERT INTO {} {row}", relation.path);
    if relation.key.is_empty() || relation.is_virtual {
        connection
            .execute(&statement, params_from_iter(params))
            .map_err(from_sqlite)?;
        let rowid = relation.rowid.map(|rowid| {
            let text = connection.last_insert_rowid().to_string();
            RowKey(BTreeMap::from([(rowid.to_owned(), Some(text))]))
        });
        return Ok(InsertedRow { key: rowid });
    }
    let statement = format!("{statement} RETURNING {}", identifiers(relation.key.iter()));
    let key = connection
        .query_row(&statement, params_from_iter(params), |row| {
            read_key(row, 0, &relation.key)
        })
        .optional()
        .map_err(from_sqlite)?;
    Ok(InsertedRow { key })
}

pub fn new_value(text: &str, column: &TableColumn) -> Value {
    let special = match (column.affinity, column.column.kind) {
        (Affinity::None, ColumnKind::Binary) => read_blob(text),
        (Affinity::None, _) => read_written_number(text).or_else(|| read_blob(text)),
        (_, ColumnKind::Boolean) => read_boolean(text),
        (Affinity::Real | Affinity::Numeric, _) => read_infinity(text),
        _ => None,
    };
    special.unwrap_or_else(|| Value::Text(text.to_owned()))
}

fn changed_value(text: &str, column: &TableColumn, params: &mut Vec<Value>) -> String {
    let usual = new_value(text, column);
    let mut choices = String::new();
    if let Some(blob) = read_blob(text).filter(|blob| *blob != usual) {
        choices.push_str(&format!(" WHEN 'blob' THEN {}", bind(params, blob)));
    }
    let is_boolean = column.column.kind == ColumnKind::Boolean && read_boolean(text).is_some();
    let text = Value::Text(text.to_owned());
    if text != usual && !is_boolean {
        choices.push_str(&format!(" WHEN 'text' THEN {}", bind(params, text)));
    }
    let usual = bind(params, usual);
    if choices.is_empty() {
        usual
    } else {
        format!(
            "CASE typeof({}){choices} ELSE {usual} END",
            column.identifier
        )
    }
}

pub fn update(
    connection: &Connection,
    table: &str,
    update: &RowUpdate,
) -> Result<Affected, AppError> {
    let relation = Relation::find(connection, table)?;
    let keys = distinct(&update.keys)?;
    if let Some(original) = &update.original {
        require_unchanged(connection, &relation, &keys, original)?;
    }
    let mut params = Vec::new();
    let mut assignments = Vec::new();
    for (name, value) in &update.values {
        let column = relation.column(name)?;
        let value = match value {
            CellInput::Null => "NULL".to_owned(),
            CellInput::Default => match &column.default {
                Some(default) => format!("({default})"),
                None => "NULL".to_owned(),
            },
            CellInput::Value { text } => changed_value(text, column, &mut params),
            CellInput::Expression { sql } => format!("(\n{sql}\n)"),
        };
        assignments.push(format!("{} = {value}", column.identifier));
    }
    if assignments.is_empty() {
        return Err(ErrorCode::RequestInvalid.into());
    }
    let statement = format!("UPDATE {} SET {}", relation.path, assignments.join(", "));
    for key in &keys {
        let mut params = params.clone();
        let condition = where_key(&relation, key, &mut params)?;
        let affected = connection
            .execute(&format!("{statement}{condition}"), params_from_iter(params))
            .map_err(from_sqlite)?;
        if affected != 1 {
            return Err(ErrorCode::RowNotFound.into());
        }
    }
    Ok(Affected {
        affected: keys.len() as u64,
    })
}

fn distinct(keys: &[RowKey]) -> Result<BTreeSet<&RowKey>, AppError> {
    if keys.is_empty() {
        return Err(ErrorCode::RequestInvalid.into());
    }
    Ok(keys.iter().collect())
}

fn require_unchanged(
    connection: &Connection,
    relation: &Relation,
    keys: &BTreeSet<&RowKey>,
    original: &BTreeMap<String, Option<String>>,
) -> Result<(), AppError> {
    let columns = original
        .keys()
        .map(|name| relation.column(name))
        .collect::<Result<Vec<_>, _>>()?;
    let mut is_changed = false;
    for key in keys {
        let cells = read_row(connection, relation, key, &columns, usize::MAX)?;
        is_changed |= cells
            .iter()
            .zip(original.values())
            .any(|(cell, text)| cell.as_ref().map(|cell| &cell.text) != text.as_ref());
    }
    if is_changed {
        return Err(ErrorCode::RowChanged.into());
    }
    Ok(())
}

pub fn delete(connection: &Connection, table: &str, keys: &[RowKey]) -> Result<Affected, AppError> {
    let relation = Relation::find(connection, table)?;
    let keys = distinct(keys)?;
    for key in &keys {
        read_row(connection, &relation, key, &[], 0)?;
    }
    for key in &keys {
        let mut params = Vec::new();
        let condition = where_key(&relation, key, &mut params)?;
        connection
            .execute(
                &format!("DELETE FROM {}{condition}", relation.path),
                params_from_iter(params),
            )
            .map_err(from_sqlite)?;
        match read_row(connection, &relation, key, &[], 0) {
            Err(error) if error.code == ErrorCode::RowNotFound => {}
            Err(error) => return Err(error),
            Ok(_) => return Err(ErrorCode::RowNotFound.into()),
        }
    }
    Ok(Affected {
        affected: keys.len() as u64,
    })
}
