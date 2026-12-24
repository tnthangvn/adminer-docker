use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::AppError;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ColumnTypes {
    pub groups: Vec<ColumnTypeGroup>,
    pub default_functions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct ColumnTypeGroup {
    pub name: String,
    pub types: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, ToSchema)]
pub struct TableChange {
    #[schema(required)]
    pub table: Option<String>,
    pub draft: TableDraft,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TableDraft {
    pub name: String,
    #[schema(required)]
    pub comment: Option<String>,
    pub columns: Vec<ColumnDraft>,
    pub indexes: Vec<IndexDraft>,
    pub foreign_keys: Vec<ForeignKeyDraft>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ColumnDraft {
    #[schema(required)]
    pub original_name: Option<String>,
    pub name: String,
    #[serde(rename = "type")]
    pub type_name: String,
    pub nullable: bool,
    pub default: DefaultDraft,
    pub identity: bool,
    #[schema(required)]
    pub comment: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DefaultDraft {
    None,
    Value { text: String },
    Expression { sql: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct IndexDraft {
    #[schema(required)]
    pub original_name: Option<String>,
    #[schema(required)]
    pub name: Option<String>,
    pub columns: Vec<String>,
    pub unique: bool,
    pub primary: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ForeignKeyDraft {
    #[schema(required)]
    pub original_name: Option<String>,
    #[schema(required)]
    pub name: Option<String>,
    pub columns: Vec<String>,
    pub referenced_schema: String,
    pub referenced_table: String,
    pub referenced_columns: Vec<String>,
    pub on_update: String,
    pub on_delete: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct TableChangePreview {
    pub statements: Vec<String>,
    pub destructive: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovedTableChange {
    #[serde(flatten)]
    pub change: TableChange,
    pub expected_statements: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct AppliedTableChange {
    pub statements: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TableMove {
    pub tables: Vec<String>,
    pub to_schema: String,
}

#[async_trait]
pub trait AlterDriver {
    async fn column_types(&self, database: &str) -> Result<ColumnTypes, AppError>;

    async fn preview_table_change(
        &self,
        database: &str,
        schema: &str,
        change: &TableChange,
    ) -> Result<TableChangePreview, AppError>;

    async fn apply_table_change(
        &self,
        database: &str,
        schema: &str,
        approved: &ApprovedTableChange,
    ) -> Result<AppliedTableChange, AppError>;

    async fn move_tables(
        &self,
        database: &str,
        schema: &str,
        request: &TableMove,
    ) -> Result<(), AppError>;

    async fn create_schema(&self, database: &str, schema: &str) -> Result<(), AppError>;

    async fn drop_schema(
        &self,
        database: &str,
        schema: &str,
        cascade: bool,
    ) -> Result<(), AppError>;
}
