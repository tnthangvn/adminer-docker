use async_trait::async_trait;
use serde::Serialize;
use utoipa::ToSchema;

use crate::{AlterDriver, AppError, QueryDriver, RowDriver, SchemaDriver, TransferDriver};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct Database {
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseSize {
    pub name: String,
    pub size_bytes: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Schema {
    pub name: String,
    pub table_count: i64,
    pub is_default: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum TableKind {
    Table,
    PartitionedTable,
    View,
    MaterializedView,
    ForeignTable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Table {
    pub name: String,
    pub kind: TableKind,
    pub comment: Option<String>,
    pub row_estimate: Option<i64>,
    pub data_bytes: Option<i64>,
    pub index_bytes: Option<i64>,
    pub total_bytes: Option<i64>,
}

#[async_trait]
pub trait SqlDriver: RowDriver + SchemaDriver + AlterDriver + QueryDriver + TransferDriver {
    async fn wait_until_connected(&self);
    async fn databases(&self) -> Result<Vec<Database>, AppError>;
    async fn database_sizes(&self) -> Result<Vec<DatabaseSize>, AppError>;
    async fn schemas(&self, database: &str) -> Result<Vec<Schema>, AppError>;
    async fn tables(&self, database: &str, schema: &str) -> Result<Vec<Table>, AppError>;
}
