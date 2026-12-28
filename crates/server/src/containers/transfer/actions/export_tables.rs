use axum::body::Bytes;
use ig_core::{AppError, ErrorCode, ExportFormat, ExportRequest};
use tokio::{
    select, spawn,
    sync::mpsc::{Receiver, channel},
};

use crate::containers::{
    browse::limits::check_filters,
    connection::registry::Registry,
    transfer::download::{Download, Packing, safe_name},
};

const WAITING_CHUNKS: usize = 4;

pub struct ExportedFile {
    pub name: String,
    pub content_type: &'static str,
    pub start: Bytes,
    pub rest: Receiver<Result<Bytes, AppError>>,
}

pub async fn run(
    registry: &Registry,
    id: &str,
    database: String,
    request: ExportRequest,
) -> Result<ExportedFile, AppError> {
    let scope = &request.scope;
    let is_dump = request.format == ExportFormat::Dump;
    let is_sql = request.format == ExportFormat::Sql || is_dump;
    let is_everything = scope.everything || is_dump && scope.whole_database;
    let tables = scope.tables.iter();
    let written = tables.filter(|t| t.data || is_sql && t.structure).count();
    let loses_rows = request.drop_existing && !request.filters.is_empty();
    let is_refused = scope.whole_database && !is_dump;
    if written == 0 && !is_everything || loses_rows || is_refused {
        return Err(ErrorCode::RequestInvalid.into());
    }
    check_filters(&request.filters)?;
    let driver = registry.sql(id)?;
    if is_dump && !registry.find(id)?.connection.capabilities.dump {
        return Err(ErrorCode::RequestInvalid.into());
    }
    let (extension, content_type) = match request.format {
        ExportFormat::Sql => ("sql", "application/sql"),
        ExportFormat::Csv => ("csv", "text/csv; charset=utf-8"),
        ExportFormat::Tsv => ("tsv", "text/tab-separated-values; charset=utf-8"),
        ExportFormat::Json => ("json", "application/json"),
        ExportFormat::Dump => ("dump", "application/octet-stream"),
    };
    let (packing, content_type) = if !is_sql && (written > 1 || scope.everything) {
        (Packing::Zip, "application/zip")
    } else if request.gzip && !is_dump {
        (Packing::Gzip, "application/gzip")
    } else {
        (Packing::Plain, content_type)
    };
    let subject = match scope.tables.as_slice() {
        _ if scope.whole_database => &database,
        [table] if !scope.everything => &table.name,
        _ => &scope.schema,
    };
    let subject = safe_name(subject);
    let name = match packing {
        Packing::Plain => format!("{subject}.{extension}"),
        Packing::Gzip => format!("{subject}.{extension}.gz"),
        Packing::Zip => format!("{subject}.zip"),
    };

    let (sender, mut chunks) = channel(WAITING_CHUNKS);
    spawn(async move {
        let mut download = Download::new(packing, extension, sender.clone());
        let work = async {
            driver.export(&database, &request, &mut download).await?;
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
        content_type,
        start,
        rest: chunks,
    })
}
