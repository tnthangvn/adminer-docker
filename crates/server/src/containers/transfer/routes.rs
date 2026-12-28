use axum::{
    Json,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, State},
    http::header::{CONTENT_DISPOSITION, CONTENT_TYPE},
    response::IntoResponse,
};
use futures_util::stream;
use ig_core::{
    ArchiveAnswer, ErrorCode, ExportRequest, ExportScope, ImportedRows, LeftOut, RowImport,
    SqlImport, SqlImportReport, TablePath,
};
use utoipa::IntoResponses;
use utoipa_axum::{router::OpenApiRouter, routes};

use super::actions::{
    export_tables::{self, ExportedFile},
    import_rows, import_sql, list_left_out, read_archive,
};
use crate::{
    containers::connection::registry::Registry,
    engine::{
        error::{ApiError, ErrorBody},
        extract::{ApiJson, ApiPath, ApiQuery},
    },
};

const MAX_REQUEST_BYTES: usize = 64 * 1024 * 1024;

#[derive(IntoResponses)]
#[expect(dead_code)]
enum Refused {
    #[response(status = 400, description = "Request is invalid")]
    Invalid(ErrorBody),
    #[response(status = 401, description = "Access token missing or wrong")]
    TokenRequired(ErrorBody),
    #[response(status = 403, description = "Host or origin not allowed")]
    Forbidden(ErrorBody),
    #[response(status = 404, description = "Connection or table not found")]
    NotFound(ErrorBody),
    #[response(status = 409, description = "A sign-in step is needed")]
    Conflict(ErrorBody),
    #[response(
        status = 422,
        description = "Refused by the database, or the file cannot be read"
    )]
    Rejected(ErrorBody),
    #[response(status = 502, description = "Server unreachable or connection lost")]
    Unreachable(ErrorBody),
    #[response(status = 504, description = "Server did not answer in time")]
    TimedOut(ErrorBody),
}

pub fn router() -> OpenApiRouter<Registry> {
    OpenApiRouter::new()
        .routes(routes!(export))
        .routes(routes!(left_out))
        .routes(routes!(import))
        .routes(routes!(read_archive_contents))
        .routes(routes!(import_into_table))
        .layer(DefaultBodyLimit::max(MAX_REQUEST_BYTES))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/{database}/export",
    operation_id = "exportTables",
    tag = "Transfer",
    params(("connectionId" = String, Path), ("database" = String, Path)),
    request_body = ExportRequest,
    responses(
        (
            status = 200,
            description = "The file; an error after it starts cuts the download off",
            content_type = "application/octet-stream",
            body = Vec<u8>,
        ),
        Refused,
    )
)]
async fn export(
    State(registry): State<Registry>,
    ApiPath((id, database)): ApiPath<(String, String)>,
    ApiJson(request): ApiJson<ExportRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let file = export_tables::run(&registry, &id, database, request).await?;
    Ok(attached(file))
}

pub fn attached(file: ExportedFile) -> impl IntoResponse {
    let start = (Some(Ok(file.start)), file.rest);
    let chunks = stream::unfold(start, |(start, mut rest)| async move {
        let chunk = match start {
            Some(chunk) => Some(chunk),
            None => rest.recv().await,
        };
        let chunk = chunk.unwrap_or_else(|| Err(ErrorCode::Unexpected.into()));
        let is_end = chunk.as_ref().is_ok_and(Bytes::is_empty);
        (!is_end).then_some((chunk, (None, rest)))
    });
    let headers = [
        (CONTENT_TYPE, file.content_type.to_owned()),
        (CONTENT_DISPOSITION, attachment(&file.name)),
    ];
    (headers, Body::from_stream(chunks))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/{database}/export/left-out",
    operation_id = "listLeftOut",
    tag = "Transfer",
    params(("connectionId" = String, Path), ("database" = String, Path)),
    request_body = ExportScope,
    responses((status = 200, description = "What a .dump file will not have", body = LeftOut), Refused)
)]
async fn left_out(
    State(registry): State<Registry>,
    ApiPath((id, database)): ApiPath<(String, String)>,
    ApiJson(scope): ApiJson<ExportScope>,
) -> Result<Json<LeftOut>, ApiError> {
    let left_out = list_left_out::run(&registry, &id, &database, &scope).await?;
    Ok(Json(left_out))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/{database}/import",
    operation_id = "importSql",
    tag = "Transfer",
    params(("connectionId" = String, Path), ("database" = String, Path), SqlImport),
    request_body(
        content = Vec<u8>,
        content_type = "application/octet-stream",
        description = "A .sql file, or a .dump file of pg_dump, plain or gzipped",
    ),
    responses((status = 200, description = "OK", body = SqlImportReport), Refused)
)]
async fn import(
    State(registry): State<Registry>,
    ApiPath((id, database)): ApiPath<(String, String)>,
    ApiQuery(options): ApiQuery<SqlImport>,
    body: Body,
) -> Result<Json<SqlImportReport>, ApiError> {
    let report = import_sql::run(&registry, &id, &database, &options, body).await?;
    Ok(Json(report))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/{database}/archive",
    operation_id = "readArchive",
    tag = "Transfer",
    params(("connectionId" = String, Path), ("database" = String, Path)),
    request_body(
        content = Vec<u8>,
        content_type = "application/octet-stream",
        description = "The start of a file",
    ),
    responses((status = 200, description = "OK", body = ArchiveAnswer), Refused)
)]
async fn read_archive_contents(
    State(registry): State<Registry>,
    ApiPath((id, _)): ApiPath<(String, String)>,
    body: Body,
) -> Result<Json<ArchiveAnswer>, ApiError> {
    let archive = read_archive::run(&registry, &id, body).await?;
    Ok(Json(ArchiveAnswer { archive }))
}

#[utoipa::path(
    post,
    path = "/connections/{connectionId}/databases/{database}/schemas/{schema}/tables/{table}/import",
    operation_id = "importRows",
    tag = "Transfer",
    params(
        ("connectionId" = String, Path),
        ("database" = String, Path),
        ("schema" = String, Path),
        ("table" = String, Path),
        RowImport,
    ),
    request_body(
        content = Vec<u8>,
        content_type = "application/octet-stream",
        description = "A .csv or .tsv file, plain or gzipped",
    ),
    responses((status = 200, description = "OK", body = ImportedRows), Refused)
)]
async fn import_into_table(
    State(registry): State<Registry>,
    ApiPath((id, database, schema, table)): ApiPath<(String, String, String, String)>,
    ApiQuery(options): ApiQuery<RowImport>,
    body: Body,
) -> Result<Json<ImportedRows>, ApiError> {
    let table = TablePath {
        database: &database,
        schema: &schema,
        table: &table,
    };
    let imported = import_rows::run(&registry, &id, table, &options, body).await?;
    Ok(Json(imported))
}

fn attachment(name: &str) -> String {
    let plain: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded: String = name
        .bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect();
    format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{encoded}")
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use tokio::sync::mpsc::channel;

    use super::*;

    async fn downloaded(start: &'static str, rest: &[&'static str]) -> Option<Bytes> {
        let (sender, chunks) = channel(4);
        for chunk in rest {
            let chunk = Bytes::from_static(chunk.as_bytes());
            sender.send(Ok(chunk)).await.unwrap();
        }
        drop(sender);
        let file = ExportedFile {
            name: "t.csv".to_owned(),
            content_type: "text/csv",
            start: Bytes::from_static(start.as_bytes()),
            rest: chunks,
        };
        let body = attached(file).into_response().into_body();
        to_bytes(body, usize::MAX).await.ok()
    }

    #[tokio::test]
    async fn a_download_without_its_end_mark_is_cut_off() {
        let file = |text: &'static str| Some(Bytes::from_static(text.as_bytes()));
        assert_eq!(downloaded("a", &["b", ""]).await, file("ab"));
        assert_eq!(downloaded("a", &[""]).await, file("a"));
        assert_eq!(downloaded("", &[]).await, file(""));
        assert_eq!(downloaded("a", &["b"]).await, None);
        assert_eq!(downloaded("a", &[]).await, None);
    }

    #[test]
    fn keeps_the_name_of_a_file() {
        assert_eq!(
            attachment("đơn 1.sql"),
            "attachment; filename=\"__n 1.sql\"; filename*=UTF-8''%C4%91%C6%A1n%201.sql"
        );
    }
}
