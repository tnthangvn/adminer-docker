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
pub struct Capabilities {
    pub sql: bool,
    pub schemas: bool,
    pub structure: bool,
    pub alter: bool,
    pub keys: bool,
    pub regex: bool,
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
            },
            Self::Postgresql => Capabilities {
                sql: true,
                schemas: true,
                structure: true,
                alter: true,
                keys: false,
                regex: true,
            },
            Self::Redis => Capabilities {
                sql: false,
                schemas: false,
                structure: false,
                alter: false,
                keys: true,
                regex: false,
            },
            Self::Sqlite => Capabilities {
                sql: true,
                schemas: false,
                structure: true,
                alter: true,
                keys: false,
                regex: false,
            },
        }
    }
}
