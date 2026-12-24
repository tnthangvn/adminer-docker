mod browse;
mod errors;
mod tls;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use async_trait::async_trait;
use ig_core::{AppError, Database, ErrorCode, Schema, SqlDriver, Table};
use tokio::time::timeout;
use tokio_postgres::{Client, Config};

use crate::{Login, Session, address::ServerAddress};

const DEFAULT_PORT: u16 = 5432;
const FALLBACK_DATABASE: &str = "postgres";
const APPLICATION_NAME: &str = "adminer-instrument";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const KEEPALIVE_IDLE: Duration = Duration::from_secs(30);
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(10);
const KEEPALIVE_RETRIES: u32 = 3;

struct Postgres {
    config: Config,
    login_database: String,
    clients: Mutex<HashMap<String, Arc<Client>>>,
}

pub async fn open(login: Login) -> Result<Session, AppError> {
    let address = ServerAddress::parse(&login.server, DEFAULT_PORT)?;
    let mut config = Config::new();
    config
        .host(&address.host)
        .port(address.port)
        .user(&login.username)
        .password(&login.password)
        .application_name(APPLICATION_NAME)
        .keepalives_idle(KEEPALIVE_IDLE)
        .keepalives_interval(KEEPALIVE_INTERVAL)
        .keepalives_retries(KEEPALIVE_RETRIES);

    let (login_database, client) = match login.database {
        Some(database) => {
            let client = connect(&config, &database).await?;
            (database, client)
        }
        None => match connect(&config, &login.username).await {
            Err(error) if error.code == ErrorCode::DatabaseNotFound => {
                let client = connect(&config, FALLBACK_DATABASE).await?;
                (FALLBACK_DATABASE.to_owned(), client)
            }
            result => (login.username, result?),
        },
    };

    Ok(Session {
        server: address.to_string(),
        driver: Arc::new(Postgres {
            config,
            clients: Mutex::new(HashMap::from([(login_database.clone(), Arc::new(client))])),
            login_database,
        }),
    })
}

async fn connect(config: &Config, database: &str) -> Result<Client, AppError> {
    let mut config = config.clone();
    config.dbname(database);
    let (client, connection) = timeout(CONNECT_TIMEOUT, config.connect(tls::connector()))
        .await
        .map_err(|_| ErrorCode::TimedOut)?
        .map_err(|error| errors::while_connecting(&error))?;
    tokio::spawn(connection);
    Ok(client)
}

impl Postgres {
    async fn client(&self, database: &str) -> Result<Arc<Client>, AppError> {
        if let Some(client) = open_client(&self.clients(), database) {
            return Ok(client);
        }
        let client = Arc::new(connect(&self.config, database).await?);
        let mut clients = self.clients();
        if let Some(existing) = open_client(&clients, database) {
            return Ok(existing);
        }
        clients.insert(database.to_owned(), client.clone());
        Ok(client)
    }

    fn clients(&self) -> MutexGuard<'_, HashMap<String, Arc<Client>>> {
        self.clients.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn open_client(clients: &HashMap<String, Arc<Client>>, database: &str) -> Option<Arc<Client>> {
    clients
        .get(database)
        .filter(|client| !client.is_closed())
        .cloned()
}

#[async_trait]
impl SqlDriver for Postgres {
    async fn databases(&self) -> Result<Vec<Database>, AppError> {
        browse::databases(&*self.client(&self.login_database).await?).await
    }

    async fn schemas(&self, database: &str) -> Result<Vec<Schema>, AppError> {
        browse::schemas(&*self.client(database).await?).await
    }

    async fn tables(&self, database: &str, schema: &str) -> Result<Vec<Table>, AppError> {
        browse::tables(&*self.client(database).await?, schema).await
    }
}
