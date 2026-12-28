use async_trait::async_trait;
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::{AppError, ErrorCode, Filter, TablePath};

#[derive(Clone, Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct SqlImport {
    pub schema: String,
    pub stop_on_error: bool,
    pub transaction: bool,
    #[serde(default)]
    #[param(required = false)]
    pub replace: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SqlImportReport {
    pub statements: u64,
    pub failed: u64,
    #[schema(max_items = 100)]
    pub errors: Vec<SqlImportError>,
    pub elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archive: Option<ArchiveReport>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct SqlImportError {
    pub statement: u64,
    pub line: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct ArchiveReport {
    pub contents: ArchiveContents,
    pub committed: bool,
    #[schema(max_items = 100)]
    pub notes: Vec<ImportNote>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveContents {
    pub database: Option<String>,
    pub server_version: Option<String>,
    pub dump_version: Option<String>,
    pub created: Option<String>,
    pub tables: u64,
    pub schemas: Vec<String>,
    pub large_objects: bool,
    pub complete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct ArchiveAnswer {
    pub archive: Option<ArchiveContents>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ImportNoteKind {
    ExtensionKept,
    NotRestored,
    AfterTransaction,
    Privileges,
    DatabaseSettings,
    Statistics,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct ImportNote {
    pub kind: ImportNoteKind,
    pub count: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct ImportProgress {
    pub statements: u64,
    pub saved: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum RowFormat {
    Csv,
    Tsv,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum RowImportMode {
    Insert,
    Upsert,
}

#[derive(Clone, Copy, Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RowImport {
    #[param(inline)]
    pub format: RowFormat,
    pub header: bool,
    #[param(inline)]
    pub mode: RowImportMode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct ImportedRows {
    pub rows: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ExportFormat {
    Sql,
    Csv,
    Tsv,
    Json,
    Dump,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExportScope {
    pub schema: String,
    #[serde(default)]
    pub whole_database: bool,
    #[serde(default)]
    pub everything: bool,
    #[serde(default)]
    pub tables: Vec<ExportedTable>,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
pub struct ExportedTable {
    pub name: String,
    pub structure: bool,
    pub data: bool,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExportRequest {
    pub scope: ExportScope,
    pub format: ExportFormat,
    pub gzip: bool,
    pub drop_existing: bool,
    #[serde(default)]
    pub filters: Vec<Filter>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LeftOut {
    pub objects: Vec<String>,
    pub large_objects: u64,
}

#[async_trait]
pub trait ByteSource: Send {
    async fn next(&mut self) -> Result<Option<Bytes>, AppError>;
}

#[async_trait]
pub trait ByteSink: Send {
    async fn start_file(&mut self, table: &str) -> Result<(), AppError>;
    async fn write(&mut self, bytes: Bytes) -> Result<(), AppError>;
}

#[async_trait]
pub trait TransferDriver: Send + Sync {
    async fn export(
        &self,
        database: &str,
        request: &ExportRequest,
        sink: &mut dyn ByteSink,
    ) -> Result<(), AppError>;

    async fn left_out(&self, _: &str, _: &ExportScope) -> Result<LeftOut, AppError> {
        Err(ErrorCode::RequestInvalid.into())
    }

    async fn import_sql(
        &self,
        database: &str,
        options: &SqlImport,
        source: &mut dyn ByteSource,
    ) -> Result<SqlImportReport, AppError>;

    async fn read_archive(
        &self,
        source: &mut dyn ByteSource,
    ) -> Result<Option<ArchiveContents>, AppError>;

    async fn import_rows(
        &self,
        table: TablePath<'_>,
        options: &RowImport,
        source: &mut dyn ByteSource,
    ) -> Result<ImportedRows, AppError>;
}
