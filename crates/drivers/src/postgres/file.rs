use bytes::Bytes;
use ig_core::{Affected, AppError, ByteSink, CellPath, ColumnKind, ErrorCode, FileVersion};
use tokio_postgres::{Client, Error, Row};

use super::{
    column::TableColumn,
    condition::{Params, where_keys},
    errors::while_querying,
    relation::Relation,
    rows::change_every_row,
    session::Session,
};
use crate::common::file_version;

const CHUNK_BYTES: usize = 4 * 1024 * 1024;
const BEGIN: &str = "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY";

struct Found {
    relation: Relation,
    content: String,
    keys: String,
    params: Params,
}

impl Found {
    async fn find(client: &Client, cell: CellPath<'_>) -> Result<Self, AppError> {
        let relation = Relation::find(client, cell.table).await?;
        let mut params = Params::default();
        let keys = where_keys(&relation, std::slice::from_ref(cell.key), &mut params)?;
        let content = binary(relation.column(cell.column)?)?;
        Ok(Self {
            relation,
            content,
            keys,
            params,
        })
    }

    async fn select(
        &self,
        client: &Client,
        selected: &str,
        locking: &str,
    ) -> Result<Row, AppError> {
        let path = &self.relation.path;
        let statement = format!("SELECT {selected} FROM {path}{}{locking}", self.keys);
        client
            .query_typed_opt(&statement, &self.params.as_typed())
            .await
            .map_err(|error| while_querying(&error))?
            .ok_or_else(|| ErrorCode::RowNotFound.into())
    }

    async fn version(&self, client: &Client, locking: &str) -> Result<FileVersion, AppError> {
        let content = &self.content;
        let selected = format!("octet_length({content}), encode(sha256({content}), 'hex')");
        let row = self.select(client, &selected, locking).await?;
        let read = || Ok((row.try_get::<_, Option<i32>>(0)?, row.try_get(1)?));
        let (bytes, digest) = read().map_err(|error: Error| while_querying(&error))?;
        Ok(file_version(bytes.and_then(|b| b.try_into().ok()), digest))
    }
}

fn binary(column: &TableColumn) -> Result<String, AppError> {
    if column.column.kind != ColumnKind::Binary {
        return Err(ErrorCode::RequestInvalid.into());
    }
    Ok(format!("{}::bytea", column.identifier))
}

pub async fn version(client: &Client, cell: CellPath<'_>) -> Result<FileVersion, AppError> {
    Found::find(client, cell).await?.version(client, "").await
}

pub async fn read(
    session: &Session,
    cell: CellPath<'_>,
    sink: &mut dyn ByteSink,
) -> Result<(), AppError> {
    session.run(BEGIN).await?;
    let found = Found::find(session, cell).await?;
    let mut start = 1;
    loop {
        let selected = format!(
            "substring({} FROM {start} FOR {CHUNK_BYTES})",
            found.content
        );
        let row = found.select(session, &selected, "").await?;
        let chunk: Option<&[u8]> = row.try_get(0).map_err(|error| while_querying(&error))?;
        let chunk = chunk.ok_or(ErrorCode::RowNotFound)?;
        if start == 1 {
            sink.start_file(cell.column).await?;
        }
        sink.write(Bytes::copy_from_slice(chunk)).await?;
        if chunk.len() < CHUNK_BYTES {
            return Ok(());
        }
        start += CHUNK_BYTES;
    }
}

pub async fn write(
    client: &Client,
    cell: CellPath<'_>,
    version: &str,
    content: Bytes,
) -> Result<Affected, AppError> {
    let mut found = Found::find(client, cell).await?;
    if found.version(client, " FOR UPDATE").await?.version != version {
        return Err(ErrorCode::RowChanged.into());
    }
    let column = found.relation.column(cell.column)?;
    let content = found.params.add_bytes(content.into());
    let statement = format!(
        "UPDATE {} SET {} = {content}{}",
        found.relation.path, column.identifier, found.keys
    );
    let keys = std::slice::from_ref(cell.key);
    change_every_row(client, &statement, &found.params, keys).await
}
