use std::{collections::HashMap, time::Duration};

use ig_core::{AppError, ErrorCode, Table, TableKind};
use rusqlite::{Connection, Row};

use super::{connection::within, errors::from_sqlite};

const SIZE_TIME_LIMIT: Duration = Duration::from_secs(1);

pub const TABLES: &str = "\
SELECT name, type, wr
FROM pragma_table_list
WHERE schema = 'main' AND type <> 'shadow' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'
ORDER BY name";

const SIZES: &str = "\
SELECT m.tbl_name, m.type = 'index', sum(s.pgsize),
    sum(s.ncell) FILTER (WHERE s.pagetype = 'leaf'), sum(s.ncell)
FROM dbstat s
JOIN sqlite_schema m ON m.name = s.name
GROUP BY 1, 2";

const ANALYZED: &str = "SELECT tbl, max(CAST(stat AS INTEGER)) FROM sqlite_stat1 GROUP BY tbl";

#[derive(Default)]
struct Size {
    data_bytes: i64,
    index_bytes: i64,
    leaf_cells: i64,
    cells: i64,
}

pub fn tables(connection: &Connection) -> Result<Vec<Table>, AppError> {
    let listed = list(connection, TABLES, |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, bool>(2)?,
        ))
    })?;
    let sizes = match within(connection, SIZE_TIME_LIMIT, || sizes(connection)) {
        Ok(sizes) => Some(sizes),
        Err(error) if is_harmless(&error) => None,
        Err(error) => return Err(error),
    };
    let analyzed: HashMap<_, _> = if sizes.is_some() {
        HashMap::new()
    } else {
        analyzed(connection).into_iter().collect()
    };

    let tables = listed.into_iter().map(|(name, type_name, has_no_rowid)| {
        let size = sizes.as_ref().and_then(|sizes| sizes.get(&name));
        let size = size.filter(|_| type_name == "table");
        let counted = size.map(|size| match has_no_rowid {
            true => size.cells,
            false => size.leaf_cells,
        });
        Table {
            kind: if type_name == "view" {
                TableKind::View
            } else {
                TableKind::Table
            },
            comment: None,
            row_estimate: counted.or_else(|| analyzed.get(&name).copied()),
            data_bytes: size.map(|size| size.data_bytes),
            index_bytes: size.map(|size| size.index_bytes),
            total_bytes: size.map(|size| size.data_bytes + size.index_bytes),
            name,
        }
    });
    Ok(tables.collect())
}

fn is_harmless(error: &AppError) -> bool {
    matches!(
        error.code,
        ErrorCode::QueryCancelled | ErrorCode::QueryFailed
    )
}

fn sizes(connection: &Connection) -> Result<HashMap<String, Size>, AppError> {
    let parts = list(connection, SIZES, |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, bool>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, Option<i64>>(3)?,
            row.get::<_, i64>(4)?,
        ))
    })?;
    let mut sizes: HashMap<_, Size> = HashMap::new();
    for (table, is_index, bytes, leaf_cells, cells) in parts {
        let size = sizes.entry(table).or_default();
        if is_index {
            size.index_bytes = bytes;
        } else {
            size.data_bytes = bytes;
            size.leaf_cells = leaf_cells.unwrap_or_default();
            size.cells = cells;
        }
    }
    Ok(sizes)
}

fn analyzed(connection: &Connection) -> Vec<(String, i64)> {
    list(connection, ANALYZED, |row| Ok((row.get(0)?, row.get(1)?))).unwrap_or_default()
}

pub fn table_names(connection: &Connection) -> Result<Vec<String>, AppError> {
    let listed = list(connection, TABLES, |row| {
        Ok((row.get(0)?, row.get::<_, String>(1)?))
    })?;
    Ok(listed
        .into_iter()
        .filter(|(_, type_name)| type_name != "view")
        .map(|(name, _)| name)
        .collect())
}

pub fn list<T>(
    connection: &Connection,
    statement: &str,
    read: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, AppError> {
    let mut statement = connection.prepare(statement).map_err(from_sqlite)?;
    statement
        .query_map([], read)
        .and_then(Iterator::collect)
        .map_err(from_sqlite)
}

pub fn count_tables(connection: &Connection) -> Result<i64, AppError> {
    let statement = format!("SELECT count(*) FROM ({TABLES})");
    connection
        .query_row(&statement, [], |row| row.get(0))
        .map_err(from_sqlite)
}
