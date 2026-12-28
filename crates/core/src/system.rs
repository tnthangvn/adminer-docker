use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum System {
    Mysql,
    Postgresql,
    Redis,
    Sqlite,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    pub sql: bool,
    pub schemas: bool,
    pub structure: bool,
    pub alter: bool,
    pub keys: bool,
    pub regex: bool,
    pub drop_databases: bool,
    pub create_databases: bool,
    pub server_sql: bool,
    pub dump: bool,
}

impl System {
    pub fn capabilities(self) -> Capabilities {
        match self {
            Self::Mysql => Capabilities {
                sql: true,
                schemas: false,
                structure: true,
                alter: true,
                keys: false,
                regex: true,
                drop_databases: true,
                create_databases: true,
                server_sql: true,
                dump: false,
            },
            Self::Postgresql => Capabilities {
                sql: true,
                schemas: true,
                structure: true,
                alter: true,
                keys: false,
                regex: true,
                drop_databases: true,
                create_databases: true,
                server_sql: true,
                dump: true,
            },
            Self::Redis => Capabilities {
                sql: false,
                schemas: false,
                structure: false,
                alter: false,
                keys: true,
                regex: false,
                drop_databases: false,
                create_databases: false,
                server_sql: false,
                dump: false,
            },
            Self::Sqlite => Capabilities {
                sql: true,
                schemas: false,
                structure: true,
                alter: true,
                keys: false,
                regex: false,
                drop_databases: false,
                create_databases: false,
                server_sql: false,
                dump: false,
            },
        }
    }
}
