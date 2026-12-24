use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{Affected, AppError, ErrorCode};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum RedisKeyType {
    String,
    Hash,
    List,
    Set,
    Zset,
    Stream,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum RedisEncoding {
    Utf8,
    Base64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct RedisText {
    pub text: String,
    pub encoding: RedisEncoding,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RedisKey {
    pub key: RedisText,
    #[serde(rename = "type")]
    pub kind: RedisKeyType,
    pub ttl_ms: Option<u64>,
    pub bytes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct RedisEntry {
    pub field: Option<RedisText>,
    pub value: RedisText,
    pub score: Option<String>,
    pub id: Option<String>,
    pub truncated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct RedisDatabase {
    pub index: u32,
    pub keys: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RedisOverview {
    pub databases: Vec<RedisDatabase>,
    pub version: Option<String>,
    pub used_memory_bytes: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
pub struct KeySearch {
    #[serde(rename = "match")]
    pub pattern: String,
    #[serde(rename = "type")]
    pub kind: Option<RedisKeyType>,
    pub cursor: Option<String>,
    #[schema(minimum = 1, maximum = 1000)]
    pub limit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct KeyPage {
    pub keys: Vec<RedisKey>,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct KeyRead {
    pub key: RedisText,
    pub cursor: Option<String>,
    #[schema(minimum = 1, maximum = 1000)]
    pub limit: u32,
    #[schema(minimum = 1)]
    pub text_limit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct KeyContent {
    pub key: RedisKey,
    pub length: u64,
    pub entries: Vec<RedisEntry>,
    pub cursor: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum KeyWriteMode {
    Create,
    Replace,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct KeyWrite {
    pub key: RedisText,
    #[serde(rename = "type")]
    pub kind: RedisKeyType,
    pub entries: Vec<RedisEntry>,
    #[schema(minimum = 1)]
    pub ttl_ms: Option<u64>,
    pub mode: KeyWriteMode,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
pub struct KeyPatch {
    pub key: RedisText,
    pub put: Vec<RedisEntry>,
    pub remove: Vec<RedisEntry>,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
pub struct KeyRename {
    pub key: RedisText,
    pub to: RedisText,
    pub overwrite: bool,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct KeyExpiry {
    pub key: RedisText,
    #[schema(minimum = 1)]
    pub ttl_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CommandReply {
    pub reply: String,
    pub elapsed_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyError {
    NotFound,
    Exists,
    WrongType,
    Other(AppError),
}

impl From<AppError> for KeyError {
    fn from(error: AppError) -> Self {
        Self::Other(error)
    }
}

impl From<ErrorCode> for KeyError {
    fn from(code: ErrorCode) -> Self {
        Self::Other(code.into())
    }
}

#[async_trait]
pub trait RedisDriver: Send + Sync {
    async fn overview(&self) -> Result<RedisOverview, KeyError>;

    async fn search_keys(&self, database: u32, search: &KeySearch) -> Result<KeyPage, KeyError>;

    async fn get_key(&self, database: u32, read: &KeyRead) -> Result<KeyContent, KeyError>;

    async fn set_key(&self, database: u32, write: &KeyWrite) -> Result<(), KeyError>;

    async fn patch_key(&self, database: u32, patch: &KeyPatch) -> Result<Affected, KeyError>;

    async fn rename_key(&self, database: u32, rename: &KeyRename) -> Result<(), KeyError>;

    async fn expire_key(&self, database: u32, expiry: &KeyExpiry) -> Result<(), KeyError>;

    async fn delete_keys(&self, database: u32, keys: &[RedisText]) -> Result<Affected, KeyError>;

    async fn run_command(&self, database: u32, command: &str) -> Result<CommandReply, KeyError>;
}
