use ig_core::{ErrorCode, System};
use ig_store::Secret;
use serde::Deserialize;
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
pub struct ConnectionInput {
    system: System,
    server: String,
    username: String,
    #[schema(write_only)]
    password: Option<String>,
    database: Option<String>,
    ssh: Option<Ssh>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Ssh {
    host: String,
    user: Option<String>,
    #[schema(minimum = 1)]
    port: Option<u16>,
    sign_in: SshSignIn,
}

#[derive(Deserialize, ToSchema)]
#[serde(tag = "method", rename_all = "camelCase")]
pub enum SshSignIn {
    Config,
    Key {
        path: String,
        #[schema(write_only)]
        passphrase: Option<String>,
    },
    Password {
        #[schema(write_only)]
        password: Option<String>,
    },
}

impl TryFrom<ConnectionInput> for ig_store::Connection {
    type Error = ErrorCode;

    fn try_from(input: ConnectionInput) -> Result<Self, ErrorCode> {
        if input.system == System::Sqlite {
            if input.ssh.is_some() {
                return Err(ErrorCode::RequestInvalid);
            }
            return Ok(Self {
                system: input.system,
                server: required(&input.server)?,
                username: String::new(),
                password: Some(Secret::new(String::new())),
                database: None,
                ssh: None,
            });
        }
        Ok(Self {
            system: input.system,
            server: input.server,
            username: input.username,
            password: input.password.map(Secret::new),
            database: input.database.filter(|name| !name.is_empty()),
            ssh: input.ssh.map(TryInto::try_into).transpose()?,
        })
    }
}

impl TryFrom<Ssh> for ig_store::Ssh {
    type Error = ErrorCode;

    fn try_from(ssh: Ssh) -> Result<Self, ErrorCode> {
        let sign_in = match ssh.sign_in {
            SshSignIn::Config => ig_store::SshSignIn::Config,
            SshSignIn::Key { path, passphrase } => ig_store::SshSignIn::Key {
                path: required(&path)?,
                passphrase: passphrase.map(Secret::new),
            },
            SshSignIn::Password { password } => ig_store::SshSignIn::Password {
                password: password.map(Secret::new),
            },
        };
        if ssh.port == Some(0) {
            return Err(ErrorCode::RequestInvalid);
        }
        Ok(Self {
            host: required(&ssh.host)?,
            user: ssh.user.and_then(|user| required(&user).ok()),
            port: ssh.port,
            sign_in,
        })
    }
}

pub fn required(text: &str) -> Result<String, ErrorCode> {
    match text.trim() {
        "" => Err(ErrorCode::RequestInvalid),
        text => Ok(text.to_owned()),
    }
}
