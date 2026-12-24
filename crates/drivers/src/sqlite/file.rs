use std::borrow::Cow;

use bytes::Bytes;
use ig_core::{Affected, AppError, ColumnKind, ErrorCode, FileVersion, RowKey};
use ring::digest::{SHA256, digest};
use rusqlite::{
    Connection, params_from_iter,
    types::{Value, ValueRef},
};
use tokio::sync::mpsc::Sender;

use super::{
    condition::{bind, where_key},
    errors::from_sqlite,
    relation::Relation,
    value::{display, write_hex},
};
use crate::common::file_version;

const CHUNK_BYTES: usize = 1024 * 1024;

fn with_content<T>(
    connection: &Connection,
    relation: &Relation,
    key: &RowKey,
    column: &str,
    work: impl FnOnce(Option<&[u8]>) -> Result<T, AppError>,
) -> Result<T, AppError> {
    let column = relation.column(column)?;
    if column.column.kind != ColumnKind::Binary {
        return Err(ErrorCode::RequestInvalid.into());
    }
    let mut params = Vec::new();
    let condition = where_key(relation, key, &mut params)?;
    let statement = format!(
        "SELECT {} FROM {}{condition}",
        column.identifier, relation.path
    );
    let mut statement = connection.prepare(&statement).map_err(from_sqlite)?;
    let mut rows = statement
        .query(params_from_iter(params))
        .map_err(from_sqlite)?;
    let row = rows.next().map_err(from_sqlite)?;
    let row = row.ok_or(ErrorCode::RowNotFound)?;
    let content = match row.get_ref(0).map_err(from_sqlite)? {
        ValueRef::Null => None,
        ValueRef::Blob(bytes) | ValueRef::Text(bytes) => Some(Cow::Borrowed(bytes)),
        number => display(number, ColumnKind::Binary, usize::MAX)
            .map(|cell| Cow::Owned(cell.text.into_bytes())),
    };
    work(content.as_deref())
}

fn version_of(content: Option<&[u8]>) -> FileVersion {
    let digest = content.map(|content| write_hex(digest(&SHA256, content).as_ref()));
    file_version(content.map(|content| content.len() as u64), digest)
}

pub fn version(
    connection: &Connection,
    table: &str,
    key: &RowKey,
    column: &str,
) -> Result<FileVersion, AppError> {
    let relation = Relation::find(connection, table)?;
    with_content(connection, &relation, key, column, |content| {
        Ok(version_of(content))
    })
}

pub fn read(
    connection: &Connection,
    table: &str,
    key: &RowKey,
    column: &str,
    chunks: &Sender<Bytes>,
) -> Result<(), AppError> {
    let relation = Relation::find(connection, table)?;
    with_content(connection, &relation, key, column, |content| {
        for chunk in content.ok_or(ErrorCode::RowNotFound)?.chunks(CHUNK_BYTES) {
            chunks
                .blocking_send(Bytes::copy_from_slice(chunk))
                .map_err(|_| ErrorCode::QueryCancelled)?;
        }
        Ok(())
    })
}

pub fn write(
    connection: &Connection,
    table: &str,
    key: &RowKey,
    column: &str,
    version: &str,
    content: Bytes,
) -> Result<Affected, AppError> {
    let relation = Relation::find(connection, table)?;
    with_content(connection, &relation, key, column, |old| {
        if version_of(old).version == version {
            Ok(())
        } else {
            Err(ErrorCode::RowChanged.into())
        }
    })?;
    let mut params = Vec::new();
    let content = bind(&mut params, Value::Blob(content.into()));
    let condition = where_key(&relation, key, &mut params)?;
    let identifier = &relation.column(column)?.identifier;
    let statement = format!(
        "UPDATE {} SET {identifier} = {content}{condition}",
        relation.path
    );
    let affected = connection
        .execute(&statement, params_from_iter(params))
        .map_err(from_sqlite)?;
    if affected != 1 {
        return Err(ErrorCode::RowNotFound.into());
    }
    Ok(Affected { affected: 1 })
}
