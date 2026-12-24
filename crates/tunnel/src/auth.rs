use std::path::{Path, PathBuf};
use std::sync::Arc;

use russh::MethodKind;
use russh::client::{AuthResult, Handle, Handler, KeyboardInteractiveAuthResponse};
use russh::keys::agent::AgentIdentity;
use russh::keys::agent::client::{AgentClient, AgentStream};
use russh::keys::{
    Algorithm, HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKey, decode_secret_key,
    load_public_key,
};

use crate::Error;

const MAX_PROMPTS: usize = 4;

type Agent = AgentClient<Box<dyn AgentStream + Send + Unpin>>;

pub enum SignIn {
    Password(String),
    Keys {
        identities: Vec<Identity>,
        identities_only: bool,
        agent: Option<PathBuf>,
    },
}

pub struct Identity {
    public: Option<PublicKey>,
    secret: Secret,
}

enum Secret {
    Open(Arc<PrivateKey>),
    Locked,
    Absent,
}

struct AskPassphrase;

impl russh::Signer for AskPassphrase {
    type Error = Error;

    async fn auth_sign(
        &mut self,
        _: &AgentIdentity,
        _: Option<HashAlg>,
        _: Vec<u8>,
    ) -> Result<Vec<u8>, Error> {
        Err(Error::PassphraseRequired)
    }
}

impl Identity {
    pub fn load(path: &Path, passphrase: Option<&str>) -> Result<Self, Error> {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let openssh = PrivateKey::from_openssh(&text).ok();
        let encrypted =
            openssh.as_ref().is_some_and(PrivateKey::is_encrypted) || text.contains("ENCRYPTED");
        let supported = !text.contains("DEK-Info:")
            || (text.contains("BEGIN RSA ") && text.contains("DEK-Info: AES-128-CBC,"));
        let secret = match passphrase.filter(|_| encrypted) {
            _ if !supported => Secret::Absent,
            None if encrypted => Secret::Locked,
            passphrase => match decode_secret_key(&text, passphrase) {
                Ok(key) => Secret::Open(Arc::new(key)),
                Err(_) if encrypted => return Err(Error::PassphraseRequired),
                Err(_) => Secret::Absent,
            },
        };
        let public = match &secret {
            Secret::Open(key) => Some(key.public_key().clone()),
            _ => openssh
                .map(|key| key.public_key().clone())
                .or_else(|| load_public_key(format!("{}.pub", path.display())).ok())
                .or_else(|| load_public_key(path).ok()),
        };
        if public.is_none() && matches!(secret, Secret::Absent) {
            return Err(Error::KeyUnreadable);
        }
        Ok(Self { public, secret })
    }

    fn is(&self, key: &PublicKey) -> bool {
        self.public
            .as_ref()
            .is_some_and(|public| public.key_data() == key.key_data())
    }
}

pub async fn sign_in<H: Handler>(
    handle: &mut Handle<H>,
    user: &str,
    method: &SignIn,
) -> Result<(), Error> {
    let AuthResult::Failure {
        remaining_methods, ..
    } = handle.authenticate_none(user).await?
    else {
        return Ok(());
    };
    match method {
        SignIn::Password(password) if remaining_methods.contains(&MethodKind::Password) => {
            match handle.authenticate_password(user, password).await? {
                AuthResult::Success => Ok(()),
                AuthResult::Failure { .. } => Err(Error::LoginFailed),
            }
        }
        SignIn::Password(password) => answer_prompts(handle, user, password).await,
        SignIn::Keys {
            identities,
            identities_only,
            agent,
        } if remaining_methods.contains(&MethodKind::PublicKey) => {
            let agent = match agent {
                Some(path) => connect_agent(path).await,
                None => None,
            };
            offer_keys(handle, user, identities, *identities_only, agent).await
        }
        SignIn::Keys { .. } => Err(Error::LoginFailed),
    }
}

async fn answer_prompts<H: Handler>(
    handle: &mut Handle<H>,
    user: &str,
    password: &str,
) -> Result<(), Error> {
    let mut response = handle
        .authenticate_keyboard_interactive_start(user, None)
        .await?;
    for _ in 0..MAX_PROMPTS {
        let answers = match response {
            KeyboardInteractiveAuthResponse::Success => return Ok(()),
            KeyboardInteractiveAuthResponse::Failure { .. } => break,
            KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => prompts
                .iter()
                .map(|prompt| if prompt.echo { "" } else { password }.to_owned())
                .collect(),
        };
        response = handle
            .authenticate_keyboard_interactive_respond(answers)
            .await?;
    }
    Err(Error::LoginFailed)
}

async fn offer_keys<H: Handler>(
    handle: &mut Handle<H>,
    user: &str,
    identities: &[Identity],
    identities_only: bool,
    mut agent: Option<Agent>,
) -> Result<(), Error> {
    let mut held = match &mut agent {
        Some(agent) => agent.request_identities().await.unwrap_or_default(),
        None => Vec::new(),
    };
    let rank = |key: &AgentIdentity| {
        let public = key.public_key();
        identities.iter().position(|identity| identity.is(&public))
    };
    held.retain(|key| !identities_only || rank(key).is_some());
    held.sort_by_key(|key| rank(key).unwrap_or(usize::MAX));

    if let Some(agent) = &mut agent {
        for key in &held {
            let hash = signature_hash(handle, &key.public_key()).await?;
            let attempt = match key.clone() {
                AgentIdentity::PublicKey { key, .. } => {
                    handle
                        .authenticate_publickey_with(user, key, hash, agent)
                        .await
                }
                AgentIdentity::Certificate { certificate, .. } => {
                    handle
                        .authenticate_certificate_with(user, certificate, hash, agent)
                        .await
                }
            };
            if let Ok(result) = attempt
                && accepted(result)?
            {
                return Ok(());
            }
        }
    }

    let mut locked = false;
    for identity in identities {
        if held.iter().any(|key| identity.is(&key.public_key())) {
            continue;
        }
        let result = match (&identity.secret, &identity.public) {
            (Secret::Open(key), _) => {
                let hash = signature_hash(handle, key.public_key()).await?;
                let key = PrivateKeyWithHashAlg::new(key.clone(), hash);
                handle.authenticate_publickey(user, key).await?
            }
            (Secret::Locked, Some(public)) => {
                let hash = signature_hash(handle, public).await?;
                handle
                    .authenticate_publickey_with(user, public.clone(), hash, &mut AskPassphrase)
                    .await?
            }
            (Secret::Locked, None) => {
                locked = true;
                continue;
            }
            (Secret::Absent, _) => continue,
        };
        if accepted(result)? {
            return Ok(());
        }
    }
    Err(if locked {
        Error::PassphraseRequired
    } else {
        Error::LoginFailed
    })
}

fn accepted(result: AuthResult) -> Result<bool, Error> {
    match result {
        AuthResult::Success => Ok(true),
        AuthResult::Failure {
            remaining_methods, ..
        } if remaining_methods.contains(&MethodKind::PublicKey) => Ok(false),
        AuthResult::Failure { .. } => Err(Error::LoginFailed),
    }
}

async fn signature_hash<H: Handler>(
    handle: &Handle<H>,
    key: &PublicKey,
) -> Result<Option<HashAlg>, Error> {
    if !matches!(key.algorithm(), Algorithm::Rsa { .. }) {
        return Ok(None);
    }
    let supported = handle.best_supported_rsa_hash().await?.flatten();
    Ok(supported.or(Some(HashAlg::Sha512)))
}

#[cfg(unix)]
async fn connect_agent(path: &Path) -> Option<Agent> {
    let agent = AgentClient::connect_uds(path).await.ok()?;
    Some(agent.dynamic())
}

#[cfg(windows)]
async fn connect_agent(path: &Path) -> Option<Agent> {
    let agent = AgentClient::connect_named_pipe(path).await.ok()?;
    Some(agent.dynamic())
}
