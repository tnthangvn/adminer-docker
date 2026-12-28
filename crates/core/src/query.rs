use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{AppError, Cell, ColumnKind};

#[derive(Clone, Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct QueryRequest {
    pub query_id: String,
    pub schema: Option<String>,
    pub sql: String,
    #[schema(minimum = 1, maximum = 10000)]
    pub row_limit: u32,
    pub stop_on_error: bool,
    pub transaction: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct QueryResults {
    pub results: Vec<StatementResult>,
    pub open_transaction: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StatementResult {
    pub sql: String,
    pub elapsed_ms: u64,
    pub error: Option<StatementError>,
    pub columns: Option<Vec<ResultColumn>>,
    pub rows: Option<Vec<Vec<Option<Cell>>>>,
    pub truncated: bool,
    pub affected: Option<u64>,
    pub notices: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct StatementError {
    pub message: String,
    pub position: Option<u32>,
    pub hint: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct ResultColumn {
    pub name: String,
    #[serde(rename = "type")]
    pub type_name: String,
    pub kind: ColumnKind,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
pub struct ExplainRequest {
    pub schema: Option<String>,
    pub sql: String,
    pub analyze: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct QueryPlan {
    pub plan: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct QueryPlace {
    pub database: Option<String>,
}

#[async_trait]
pub trait QueryDriver: Send + Sync {
    async fn query_place(&self) -> Result<QueryPlace, AppError>;

    async fn run_query(
        &self,
        database: Option<&str>,
        request: &QueryRequest,
    ) -> Result<QueryResults, AppError>;

    fn cancel_query(&self, query_id: &str);

    async fn explain(
        &self,
        database: Option<&str>,
        request: &ExplainRequest,
    ) -> Result<QueryPlan, AppError>;
}
