use ig_core::System;
use ig_store::SshSignIn;
use serde::Serialize;
use utoipa::ToSchema;

use crate::containers::connection::registry::Registry;

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    id: String,
    name: String,
    system: System,
    server: String,
    username: String,
    database: Option<String>,
    ssh: Option<ProfileSsh>,
    saves_passwords: bool,
    has_password: bool,
    has_ssh_secret: bool,
    is_open: bool,
}

#[derive(Serialize, ToSchema)]
pub struct ProfileSsh {
    host: String,
    user: Option<String>,
    port: Option<u16>,
    method: SshMethod,
    path: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum SshMethod {
    Config,
    Key,
    Password,
}

impl Profile {
    pub fn new(registry: &Registry, profile: ig_store::Profile) -> Self {
        let is_open = registry.is_open(&profile.id);
        let has_ssh_secret = profile.ssh_secret().is_some();
        let connection = profile.connection;
        Self {
            id: profile.id,
            name: profile.name,
            system: connection.system,
            server: connection.server,
            username: connection.username,
            database: connection.database,
            ssh: connection.ssh.map(Into::into),
            saves_passwords: profile.save_passwords,
            has_password: connection.password.is_some(),
            has_ssh_secret,
            is_open,
        }
    }
}

impl From<ig_store::Ssh> for ProfileSsh {
    fn from(ssh: ig_store::Ssh) -> Self {
        let (method, path) = match ssh.sign_in {
            SshSignIn::Config => (SshMethod::Config, None),
            SshSignIn::Key { path, .. } => (SshMethod::Key, Some(path)),
            SshSignIn::Password { .. } => (SshMethod::Password, None),
        };
        Self {
            host: ssh.host,
            user: ssh.user,
            port: ssh.port,
            method,
            path,
        }
    }
}
