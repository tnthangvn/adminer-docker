use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{AppError, Database, ErrorCode};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseOptions {
    pub names: Vec<String>,
    pub ignores_case: bool,
    pub owners: Vec<String>,
    #[schema(required)]
    pub default_owner: Option<String>,
    pub templates: Vec<DatabaseTemplate>,
    #[schema(required)]
    pub default_template: Option<String>,
    pub encodings: Vec<DatabaseEncoding>,
    pub default_encoding: String,
    pub collations: Vec<DatabaseCollation>,
    pub default_collation: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct DatabaseTemplate {
    pub name: String,
    pub encoding: String,
    pub collation: String,
    pub ctype: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseEncoding {
    pub name: String,
    #[schema(required)]
    pub default_collation: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct DatabaseCollation {
    pub name: String,
    #[schema(required)]
    pub encoding: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, ToSchema)]
pub struct DatabaseDraft {
    pub name: String,
    #[schema(required)]
    pub owner: Option<String>,
    #[schema(required)]
    pub template: Option<String>,
    #[schema(required)]
    pub encoding: Option<String>,
    #[schema(required)]
    pub collation: Option<String>,
    #[schema(required)]
    pub ctype: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct DatabasePreview {
    pub statement: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovedDatabase {
    #[serde(flatten)]
    pub draft: DatabaseDraft,
    pub expected_statement: String,
}

#[async_trait]
pub trait DatabaseDriver: Send + Sync {
    async fn database_options(&self) -> Result<DatabaseOptions, AppError> {
        Err(ErrorCode::Unsupported.into())
    }

    async fn preview_database(&self, _: &DatabaseDraft) -> Result<DatabasePreview, AppError> {
        Err(ErrorCode::Unsupported.into())
    }

    async fn create_database(&self, _: &ApprovedDatabase) -> Result<Database, AppError> {
        Err(ErrorCode::Unsupported.into())
    }
}
