use std::env;
use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Ssh {
    pub host: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub sign_in: SshSignIn,
}

#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(tag = "method", rename_all = "camelCase")]
pub enum SshSignIn {
    Config,
    Key {
        path: String,
        passphrase: Option<String>,
    },
    Password {
        password: String,
    },
}

impl fmt::Debug for SshSignIn {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config => formatter.write_str("Config"),
            Self::Key { path, .. } => formatter
                .debug_struct("Key")
                .field("path", path)
                .finish_non_exhaustive(),
            Self::Password { .. } => formatter.debug_struct("Password").finish_non_exhaustive(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SshHost {
    pub alias: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub hostname: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct HostKey {
    pub host: String,
    pub port: u16,
    pub algorithm: String,
    pub fingerprint: String,
}

#[derive(Clone, Debug)]
pub struct Local {
    pub home: PathBuf,
    pub user: String,
    pub agent: Option<PathBuf>,
}

impl Local {
    pub fn from_env(home: PathBuf) -> Self {
        let agent = env::var_os("SSH_AUTH_SOCK")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from);
        Self {
            home,
            user: env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap_or_default(),
            agent: if cfg!(windows) {
                agent.or_else(|| Some(r"\\.\pipe\openssh-ssh-agent".into()))
            } else {
                agent
            },
        }
    }
}
