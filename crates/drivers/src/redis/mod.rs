mod command;
mod errors;
mod keys;
mod link;
mod patch;
mod read;
mod slot;
mod text;
mod write;

use std::{collections::HashMap, sync::Arc};

use async_trait::async_trait;
use ig_core::{
    Affected, AppError, CommandReply, ErrorCode, KeyContent, KeyExpiry, KeyPage, KeyPatch, KeyRead,
    KeyRename, KeySearch, KeyWrite, RedisDriver, RedisOverview, RedisText,
};
use tokio::sync::Mutex;

use self::link::{Link, Live};
use crate::{Dialer, Driver, Login, Session, address::ServerAddress};

const DEFAULT_PORT: u16 = 6379;
const TLS_SCHEME: &str = "rediss://";
const PLAIN_SCHEME: &str = "redis://";

struct Redis {
    link: Link,
    login_database: u32,
    shared: Mutex<HashMap<u32, Arc<Live>>>,
}

pub async fn open(login: Login, dialer: Option<Arc<dyn Dialer>>) -> Result<Session, AppError> {
    let server = login.server.trim();
    let (address, tls) = match server.strip_prefix(TLS_SCHEME) {
        Some(address) => (address, true),
        None => (server.strip_prefix(PLAIN_SCHEME).unwrap_or(server), false),
    };
    let address = ServerAddress::parse(address, DEFAULT_PORT)?;
    let login_database = match login.database.as_deref().map(str::trim) {
        None | Some("") => 0,
        Some(database) => database.parse().map_err(|_| ErrorCode::RequestInvalid)?,
    };
    let server = format!("{}{address}", if tls { TLS_SCHEME } else { "" });
    let link = Link {
        host: address.host,
        port: address.port,
        tls,
        username: login.username,
        password: login.password,
        dialer,
    };
    let first = Arc::new(link.connect(login_database).await?);
    Ok(Session {
        server,
        driver: Driver::Redis(Arc::new(Redis {
            link,
            login_database,
            shared: Mutex::new(HashMap::from([(login_database, first)])),
        })),
    })
}

impl Redis {
    async fn shared(&self, database: u32) -> Result<Arc<Live>, AppError> {
        let mut shared = self.shared.lock().await;
        if let Some(live) = shared.get(&database)
            && live.answers().await
        {
            return Ok(live.clone());
        }
        let live = Arc::new(self.link.connect(database).await?);
        shared.insert(database, live.clone());
        Ok(live)
    }
}

#[async_trait]
impl RedisDriver for Redis {
    async fn wait_until_connected(&self) {
        drop(self.shared.lock().await);
    }

    async fn overview(&self) -> Result<RedisOverview, AppError> {
        keys::overview(&*self.shared(self.login_database).await?).await
    }

    async fn search_keys(&self, database: u32, search: &KeySearch) -> Result<KeyPage, AppError> {
        keys::search(&*self.shared(database).await?, search).await
    }

    async fn get_key(&self, database: u32, read: &KeyRead) -> Result<KeyContent, AppError> {
        read::get(&*self.shared(database).await?, read).await
    }

    async fn set_key(&self, database: u32, write: &KeyWrite) -> Result<(), AppError> {
        write::set(&*self.shared(database).await?, write).await
    }

    async fn patch_key(&self, database: u32, patch: &KeyPatch) -> Result<Affected, AppError> {
        patch::apply(&self.link.connect(database).await?, patch).await
    }

    async fn rename_key(&self, database: u32, rename: &KeyRename) -> Result<(), AppError> {
        write::rename(&*self.shared(database).await?, rename).await
    }

    async fn expire_key(&self, database: u32, expiry: &KeyExpiry) -> Result<(), AppError> {
        write::expire(&*self.shared(database).await?, expiry).await
    }

    async fn delete_keys(&self, database: u32, keys: &[RedisText]) -> Result<Affected, AppError> {
        write::delete(&*self.shared(database).await?, keys).await
    }

    async fn run_command(&self, database: u32, command: &str) -> Result<CommandReply, AppError> {
        let words = command::parse(command)?;
        command::run(&self.link.connect(database).await?, &words).await
    }
}
