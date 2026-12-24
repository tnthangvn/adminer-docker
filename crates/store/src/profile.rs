use std::{fmt, mem};

use ig_core::System;
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("[hidden]")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub save_passwords: bool,
    pub connection: Connection,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileInput {
    pub name: String,
    pub save_passwords: bool,
    pub connection: Connection,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    pub system: System,
    pub server: String,
    pub username: String,
    pub password: Option<Secret>,
    pub database: Option<String>,
    pub ssh: Option<Ssh>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ssh {
    pub host: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub sign_in: SshSignIn,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "lowercase")]
pub enum SshSignIn {
    Config,
    Key {
        path: String,
        passphrase: Option<Secret>,
    },
    Password {
        password: Option<Secret>,
    },
}

impl SshSignIn {
    pub fn secret(&self) -> Option<&Secret> {
        match self {
            Self::Config => None,
            Self::Key { passphrase, .. } => passphrase.as_ref(),
            Self::Password { password } => password.as_ref(),
        }
    }

    fn secret_mut(&mut self) -> Option<&mut Option<Secret>> {
        match self {
            Self::Config => None,
            Self::Key { passphrase, .. } => Some(passphrase),
            Self::Password { password } => Some(password),
        }
    }
}

impl Profile {
    pub fn ssh_secret(&self) -> Option<&Secret> {
        self.connection.ssh.as_ref()?.sign_in.secret()
    }

    pub(crate) fn build(id: String, input: ProfileInput, saved: Option<&Profile>) -> Self {
        let mut profile = Self {
            id,
            name: input.name,
            save_passwords: input.save_passwords,
            connection: input.connection,
        };
        let keep = profile.save_passwords;

        settle(
            &mut profile.connection.password,
            saved.and_then(|saved| saved.connection.password.as_ref()),
            keep,
        );
        if let Some(ssh) = &mut profile.connection.ssh {
            let saved_secret = saved
                .and_then(|saved| saved.connection.ssh.as_ref())
                .filter(|saved| {
                    mem::discriminant(&saved.sign_in) == mem::discriminant(&ssh.sign_in)
                })
                .and_then(|saved| saved.sign_in.secret());
            if let Some(secret) = ssh.sign_in.secret_mut() {
                settle(secret, saved_secret, keep);
            }
        }
        profile
    }
}

fn settle(secret: &mut Option<Secret>, saved: Option<&Secret>, keep: bool) {
    *secret = secret
        .take()
        .or_else(|| saved.cloned())
        .filter(|secret| keep && !secret.expose().is_empty());
}
