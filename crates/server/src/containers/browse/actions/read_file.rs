use axum::body::Bytes;
use ig_core::{AppError, ErrorCode, RowKey};
use tokio::{select, spawn, sync::mpsc::channel};

use crate::containers::{
    browse::row_routes::TableParams,
    connection::registry::Registry,
    transfer::{
        actions::export_tables::ExportedFile,
        download::{Download, Packing, safe_name},
    },
};

const WAITING_CHUNKS: usize = 2;
const CONTENT_TYPE: &str = "application/octet-stream";

pub async fn run(
    registry: &Registry,
    table: TableParams,
    key: RowKey,
    column: String,
) -> Result<ExportedFile, AppError> {
    let driver = registry.sql(&table.connection_id)?;
    let name = safe_name(&format!("{}-{column}.bin", table.table));
    let (sender, mut chunks) = channel(WAITING_CHUNKS);
    spawn(async move {
        let mut download = Download::new(Packing::Plain, "bin", sender.clone());
        let work = async {
            let cell = table.cell(&key, &column);
            driver.read_file(cell, &mut download).await?;
            download.finish().await
        };
        let result = select! {
            result = work => result,
            () = sender.closed() => return,
        };
        let _ = sender.send(result.map(|()| Bytes::new())).await;
    });
    let start = chunks.recv().await.ok_or(ErrorCode::Unexpected)??;
    Ok(ExportedFile {
        name,
        content_type: CONTENT_TYPE,
        start,
        rest: chunks,
    })
}
