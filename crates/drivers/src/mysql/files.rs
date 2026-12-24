use bytes::Bytes;
use ig_core::{
    Affected, AppError, ByteSink, CellPath, ColumnKind, ErrorCode, FileVersion, RowCells, RowKey,
    TablePath,
};
use mysql_async::{Value, prelude::Queryable};

use super::{
    column::TableColumn,
    condition::where_keys,
    errors::{refused, while_querying},
    pool::Connection,
    relation::Relation,
    rows,
    session::Session,
};
use crate::common::{file_version, shorten};

const CHUNK_BYTES: usize = 4 * 1024 * 1024;
const REPEATABLE: &str = "SET SESSION TRANSACTION ISOLATION LEVEL REPEATABLE READ";
const BEGIN: &str = "START TRANSACTION WITH CONSISTENT SNAPSHOT, READ ONLY";

struct Found {
    path: String,
    content: String,
    keys: String,
    values: Vec<Value>,
}

impl Found {
    async fn find(client: &mut Connection, cell: CellPath<'_>) -> Result<Self, AppError> {
        let relation = Relation::find(client, cell.table).await?;
        let mut values = Vec::new();
        let keys = where_keys(&relation, std::slice::from_ref(cell.key), &mut values)?;
        let column = relation.column(cell.column)?;
        if column.column.kind != ColumnKind::Binary {
            return Err(ErrorCode::RequestInvalid.into());
        }
        Ok(Self {
            content: column.identifier.clone(),
            path: relation.path,
            keys,
            values,
        })
    }

    async fn version(
        &self,
        client: &mut Connection,
        locking: &str,
    ) -> Result<FileVersion, AppError> {
        let Self {
            path,
            content,
            keys,
            values,
        } = self;
        let statement = format!(
            "SELECT OCTET_LENGTH({content}), SHA2({content}, 256) FROM {path}{keys}{locking}"
        );
        let rows = client.query::<2>(&statement, values.clone()).await?;
        let [bytes, digest] = rows.into_iter().next().ok_or(ErrorCode::RowNotFound)?;
        Ok(file_version(bytes.and_then(|b| b.parse().ok()), digest))
    }

    async fn part(
        &self,
        client: &mut Connection,
        start: usize,
        length: usize,
    ) -> Result<Vec<u8>, AppError> {
        let statement = format!(
            "SELECT SUBSTRING({}, {start}, {length}) FROM {}{}",
            self.content, self.path, self.keys
        );
        let row: Option<Option<Vec<u8>>> = client
            .conn
            .exec_first(statement, self.values.clone())
            .await
            .map_err(|error| while_querying(&error))?;
        row.flatten().ok_or_else(|| ErrorCode::RowNotFound.into())
    }
}

pub async fn row(
    client: &mut Connection,
    table: TablePath<'_>,
    key: &RowKey,
) -> Result<RowCells, AppError> {
    let relation = Relation::find(client, table).await?;
    let binary = relation.columns.iter().filter(|column| is_binary(column));
    let sizes: Vec<_> = binary
        .map(|column| format!("OCTET_LENGTH({})", column.identifier))
        .collect();
    if !sizes.is_empty() {
        let limit = client.max_statement;
        for size in select(client, &relation, key, &sizes).await? {
            let size = size.and_then(|size| size.parse::<usize>().ok());
            if size.is_some_and(|size| size > limit / 2) {
                return Err(refused(format!(
                    "This row has a file too large to read as text: max_allowed_packet of the \
                    server allows {limit} bytes."
                )));
            }
        }
    }
    rows::get(client, table, key).await
}

pub async fn row_start(
    client: &mut Connection,
    table: TablePath<'_>,
    key: &RowKey,
    binary_limit: u32,
) -> Result<RowCells, AppError> {
    let relation = Relation::find(client, table).await?;
    let selected: Vec<_> = relation
        .columns
        .iter()
        .map(|column| match is_binary(column) {
            true => column.text_start(binary_limit.saturating_add(1)),
            false => column.text(),
        })
        .collect();
    let texts = select(client, &relation, key, &selected).await?;
    let cells = relation.columns.iter().zip(texts);
    Ok(RowCells {
        cells: cells
            .map(|(column, text)| {
                let limit = if is_binary(column) {
                    binary_limit as usize
                } else {
                    usize::MAX
                };
                shorten(text, limit)
            })
            .collect(),
    })
}

fn is_binary(column: &TableColumn) -> bool {
    column.column.kind == ColumnKind::Binary
}

async fn select(
    client: &mut Connection,
    relation: &Relation,
    key: &RowKey,
    selected: &[String],
) -> Result<Vec<Option<String>>, AppError> {
    let mut values = Vec::new();
    let keys = where_keys(relation, std::slice::from_ref(key), &mut values)?;
    let statement = format!(
        "SELECT {} FROM {}{keys}",
        selected.join(", "),
        relation.path
    );
    let rows = client.query_all(&statement, values).await?;
    rows.into_iter()
        .next()
        .ok_or_else(|| ErrorCode::RowNotFound.into())
}

pub async fn version(client: &mut Connection, cell: CellPath<'_>) -> Result<FileVersion, AppError> {
    let found = Found::find(client, cell).await?;
    found.version(client, "").await
}

pub async fn read(
    session: &mut Session,
    cell: CellPath<'_>,
    sink: &mut dyn ByteSink,
) -> Result<(), AppError> {
    session.run(REPEATABLE).await?;
    session.run(BEGIN).await?;
    let found = Found::find(session, cell).await?;
    let length = CHUNK_BYTES.min(session.max_statement);
    let mut start = 1;
    loop {
        let part = found.part(session, start, length).await?;
        if start == 1 {
            sink.start_file(cell.column).await?;
        }
        let is_last = part.len() < length;
        sink.write(part.into()).await?;
        if is_last {
            return Ok(());
        }
        start += length;
    }
}

pub async fn write(
    client: &mut Connection,
    cell: CellPath<'_>,
    version: &str,
    content: Bytes,
) -> Result<Affected, AppError> {
    let found = Found::find(client, cell).await?;
    let limit = client.max_statement;
    if content.len() > limit {
        return Err(refused(format!(
            "The file has {} bytes, more than max_allowed_packet of the server allows ({limit}).",
            content.len()
        )));
    }
    if found.version(client, " FOR UPDATE").await?.version != version {
        return Err(ErrorCode::RowChanged.into());
    }
    let statement = format!(
        "UPDATE {} SET {} = ?{}",
        found.path, found.content, found.keys
    );
    let mut values = vec![Value::Bytes(content.into())];
    values.extend(found.values);
    let affected = client.execute(&statement, values).await?;
    if affected == 1 {
        Ok(Affected { affected })
    } else {
        Err(ErrorCode::RowNotFound.into())
    }
}
