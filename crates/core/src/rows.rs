use std::collections::BTreeMap;

use async_trait::async_trait;
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{AppError, ByteSink, Column, ErrorCode, TableKind};

#[derive(Clone, Copy)]
pub struct TablePath<'a> {
    pub database: &'a str,
    pub schema: &'a str,
    pub table: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TableColumns {
    pub kind: TableKind,
    pub columns: Vec<Column>,
    pub row_key: Vec<String>,
    pub comment: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct Cell {
    pub text: String,
    pub truncated: bool,
}

#[derive(
    Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ToSchema,
)]
pub struct RowKey(pub BTreeMap<String, Option<String>>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum FilterOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Contains,
    NotContains,
    StartsWith,
    In,
    NotIn,
    Matches,
    NotMatches,
    IsNull,
    IsNotNull,
}

impl FilterOp {
    pub fn is_negative(self) -> bool {
        matches!(
            self,
            Self::Ne | Self::NotContains | Self::NotIn | Self::NotMatches | Self::IsNotNull
        )
    }
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
pub struct Filter {
    pub column: Option<String>,
    pub op: FilterOp,
    pub value: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
pub struct Sort {
    pub column: String,
    pub descending: bool,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RowSearch {
    pub filters: Vec<Filter>,
    pub sorts: Vec<Sort>,
    pub columns: Option<Vec<String>>,
    #[schema(minimum = 1, maximum = 1000)]
    pub limit: u32,
    pub offset: u64,
    #[schema(minimum = 1)]
    pub text_limit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RowPage {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Option<Cell>>>,
    pub keys: Option<Vec<RowKey>>,
    pub has_more: bool,
    pub sql: String,
    pub elapsed_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct RowCount {
    pub count: i64,
    pub exact: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct RowCells {
    pub cells: Vec<Option<Cell>>,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CellInput {
    Null,
    Default,
    Value { text: String },
    Expression { sql: String },
}

pub type RowValues = BTreeMap<String, CellInput>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct InsertedRow {
    pub key: Option<RowKey>,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
pub struct RowUpdate {
    pub keys: Vec<RowKey>,
    pub values: BTreeMap<String, CellInput>,
    #[serde(default)]
    pub original: Option<BTreeMap<String, Option<String>>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct Affected {
    pub affected: u64,
}

#[derive(Clone, Copy)]
pub struct CellPath<'a> {
    pub table: TablePath<'a>,
    pub key: &'a RowKey,
    pub column: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct FileVersion {
    pub bytes: Option<u64>,
    pub version: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ActionKind {
    Vacuum,
    Analyze,
    Truncate,
    Drop,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
pub struct TableAction {
    pub action: ActionKind,
    pub tables: Vec<String>,
    pub cascade: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct ActionResult {
    pub table: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct ActionResults {
    pub results: Vec<ActionResult>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct TextMatch {
    pub table: String,
    pub column: String,
    pub count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct TextMatches {
    pub matches: Vec<TextMatch>,
    pub skipped: Vec<String>,
}

#[async_trait]
pub trait RowDriver: Send + Sync {
    async fn columns(&self, table: TablePath<'_>) -> Result<TableColumns, AppError>;

    async fn search_rows(
        &self,
        table: TablePath<'_>,
        search: &RowSearch,
    ) -> Result<RowPage, AppError>;

    async fn count_rows(
        &self,
        table: TablePath<'_>,
        filters: &[Filter],
    ) -> Result<RowCount, AppError>;

    async fn get_row(&self, table: TablePath<'_>, key: &RowKey) -> Result<RowCells, AppError>;

    async fn get_row_start(
        &self,
        table: TablePath<'_>,
        key: &RowKey,
        _binary_limit: u32,
    ) -> Result<RowCells, AppError> {
        self.get_row(table, key).await
    }

    async fn file_version(&self, _cell: CellPath<'_>) -> Result<FileVersion, AppError> {
        Err(ErrorCode::Unsupported.into())
    }

    async fn read_file(
        &self,
        _cell: CellPath<'_>,
        _sink: &mut dyn ByteSink,
    ) -> Result<(), AppError> {
        Err(ErrorCode::Unsupported.into())
    }

    async fn write_file(
        &self,
        _cell: CellPath<'_>,
        _version: &str,
        _content: Bytes,
    ) -> Result<Affected, AppError> {
        Err(ErrorCode::Unsupported.into())
    }

    async fn insert_row(
        &self,
        table: TablePath<'_>,
        values: &RowValues,
    ) -> Result<InsertedRow, AppError>;

    async fn update_rows(
        &self,
        table: TablePath<'_>,
        update: &RowUpdate,
    ) -> Result<Affected, AppError>;

    async fn delete_rows(
        &self,
        table: TablePath<'_>,
        keys: &[RowKey],
    ) -> Result<Affected, AppError>;

    async fn run_table_action(
        &self,
        database: &str,
        schema: &str,
        action: &TableAction,
    ) -> Result<ActionResults, AppError>;

    async fn find_text(
        &self,
        database: &str,
        schema: &str,
        text: &str,
        limit_per_table: u32,
    ) -> Result<TextMatches, AppError>;
}
