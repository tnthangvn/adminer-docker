use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{Affected, AppError};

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
    #[serde(default)]
    pub original: Vec<RedisEntry>,
    pub put: Vec<RedisEntry>,
    #[serde(default)]
    pub add: Vec<RedisEntry>,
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

#[async_trait]
pub trait RedisDriver: Send + Sync {
    async fn wait_until_connected(&self);

    async fn overview(&self) -> Result<RedisOverview, AppError>;

    async fn search_keys(&self, database: u32, search: &KeySearch) -> Result<KeyPage, AppError>;

    async fn get_key(&self, database: u32, read: &KeyRead) -> Result<KeyContent, AppError>;

    async fn set_key(&self, database: u32, write: &KeyWrite) -> Result<(), AppError>;

    async fn patch_key(&self, database: u32, patch: &KeyPatch) -> Result<Affected, AppError>;

    async fn rename_key(&self, database: u32, rename: &KeyRename) -> Result<(), AppError>;

    async fn expire_key(&self, database: u32, expiry: &KeyExpiry) -> Result<(), AppError>;

    async fn delete_keys(&self, database: u32, keys: &[RedisText]) -> Result<Affected, AppError>;

    async fn run_command(&self, database: u32, command: &str) -> Result<CommandReply, AppError>;
}
