mod actions;
mod browse;
mod column;
mod condition;
mod ddl;
mod errors;
mod graph;
mod link;
mod pool;
mod relation;
mod rows;
mod search;
mod structure;
mod tls;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use async_trait::async_trait;
use ig_core::{
    ActionKind, ActionResults, Affected, AppError, Database, ErrorCode, Filter, InsertedRow,
    RowCells, RowCount, RowDriver, RowKey, RowPage, RowSearch, RowUpdate, RowValues, Schema,
    SchemaDriver, SchemaGraph, SqlDriver, Structure, Table, TableAction, TableColumns, TablePath,
    TextMatches,
};
use tokio_postgres::Config;

use self::{
    link::{Link, Via},
    pool::{Connection, Pool},
    relation::Relation,
};
use crate::{Dialer, Login, Session, address::ServerAddress};

const DEFAULT_PORT: u16 = 5432;
const FALLBACK_DATABASE: &str = "postgres";
const APPLICATION_NAME: &str = "adminer-instrument";
const KEEPALIVE_IDLE: Duration = Duration::from_secs(30);
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(10);
const KEEPALIVE_RETRIES: u32 = 3;

struct Postgres {
    link: Link,
    login_database: String,
    pools: Mutex<HashMap<String, Arc<Pool>>>,
}

pub async fn open(login: Login, dialer: Option<Arc<dyn Dialer>>) -> Result<Session, AppError> {
    let address = ServerAddress::parse(&login.server, DEFAULT_PORT)?;
    let mut config = Config::new();
    config
        .host(&address.host)
        .port(address.port)
        .user(&login.username)
        .application_name(APPLICATION_NAME)
        .keepalives_idle(KEEPALIVE_IDLE)
        .keepalives_interval(KEEPALIVE_INTERVAL)
        .keepalives_retries(KEEPALIVE_RETRIES);
    if !login.password.is_empty() {
        config.password(&login.password);
    }
    let via = dialer.map(|dialer| Via {
        dialer,
        host: address.host.clone(),
        port: address.port,
    });
    let link = Link::new(config, via);

    let (login_database, connection) = match login.database {
        Some(database) => {
            let connection = connect(&link, &database).await?;
            (database, connection)
        }
        None => match connect(&link, &login.username).await {
            Err(error) if error.code == ErrorCode::DatabaseNotFound => {
                let connection = connect(&link, FALLBACK_DATABASE).await?;
                (FALLBACK_DATABASE.to_owned(), connection)
            }
            result => (login.username, result?),
        },
    };
    let pool = Pool::new(link.for_database(&login_database), Some(connection));

    Ok(Session {
        server: address.to_string(),
        driver: Arc::new(Postgres {
            link,
            pools: Mutex::new(HashMap::from([(login_database.clone(), pool)])),
            login_database,
        }),
    })
}

async fn connect(link: &Link, database: &str) -> Result<Connection, AppError> {
    Connection::open(&link.for_database(database)).await
}

impl Postgres {
    fn pool(&self, database: &str) -> Arc<Pool> {
        self.pools
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(database.to_owned())
            .or_insert_with(|| Pool::new(self.link.for_database(database), None))
            .clone()
    }
}

#[async_trait]
impl SqlDriver for Postgres {
    async fn wait_until_connected(&self) {
        self.link.settled().await;
    }

    async fn databases(&self) -> Result<Vec<Database>, AppError> {
        let lease = self.pool(&self.login_database).begin().await?;
        let databases = browse::databases(&lease).await;
        lease.finish(databases).await
    }

    async fn schemas(&self, database: &str) -> Result<Vec<Schema>, AppError> {
        let lease = self.pool(database).begin().await?;
        let schemas = browse::schemas(&lease).await;
        lease.finish(schemas).await
    }

    async fn tables(&self, database: &str, schema: &str) -> Result<Vec<Table>, AppError> {
        let lease = self.pool(database).begin().await?;
        let tables = browse::tables(&lease, schema).await;
        lease.finish(tables).await
    }
}

#[async_trait]
impl RowDriver for Postgres {
    async fn columns(&self, table: TablePath<'_>) -> Result<TableColumns, AppError> {
        let lease = self.pool(table.database).begin().await?;
        let relation = Relation::find(&lease, table).await;
        Ok(lease.finish(relation).await?.into())
    }

    async fn search_rows(
        &self,
        table: TablePath<'_>,
        search: &RowSearch,
    ) -> Result<RowPage, AppError> {
        let lease = self.pool(table.database).begin().await?;
        let page = rows::search(&lease, table, search).await;
        lease.finish(page).await
    }

    async fn count_rows(
        &self,
        table: TablePath<'_>,
        filters: &[Filter],
    ) -> Result<RowCount, AppError> {
        let lease = self.pool(table.database).begin().await?;
        let count = rows::count(&lease, table, filters).await;
        lease.finish(count).await
    }

    async fn get_row(&self, table: TablePath<'_>, key: &RowKey) -> Result<RowCells, AppError> {
        let lease = self.pool(table.database).begin().await?;
        let cells = rows::get(&lease, table, key).await;
        lease.finish(cells).await
    }

    async fn insert_row(
        &self,
        table: TablePath<'_>,
        values: &RowValues,
    ) -> Result<InsertedRow, AppError> {
        let lease = self.pool(table.database).begin().await?;
        let inserted = rows::insert(&lease, table, values).await;
        lease.finish(inserted).await
    }

    async fn update_rows(
        &self,
        table: TablePath<'_>,
        update: &RowUpdate,
    ) -> Result<Affected, AppError> {
        let lease = self.pool(table.database).begin().await?;
        let affected = rows::update(&lease, table, update).await;
        lease.finish(affected).await
    }

    async fn delete_rows(
        &self,
        table: TablePath<'_>,
        keys: &[RowKey],
    ) -> Result<Affected, AppError> {
        let lease = self.pool(table.database).begin().await?;
        let affected = rows::delete(&lease, table, keys).await;
        lease.finish(affected).await
    }

    async fn run_table_action(
        &self,
        database: &str,
        schema: &str,
        action: &TableAction,
    ) -> Result<ActionResults, AppError> {
        let pool = self.pool(database);
        if matches!(action.action, ActionKind::Vacuum | ActionKind::Analyze) {
            let lease = pool.begin_unwrapped().await?;
            let results = actions::maintain(&lease, schema, action).await;
            lease.finish_unwrapped().await?;
            return results;
        }
        let lease = pool.begin().await?;
        let results = actions::change(&lease, schema, action).await;
        match lease.finish(results).await {
            Err(error) => {
                let message = actions::refusal(error)?;
                Ok(actions::same_result(action, Some(&message)))
            }
            results => results,
        }
    }

    async fn find_text(
        &self,
        database: &str,
        schema: &str,
        text: &str,
        limit_per_table: u32,
    ) -> Result<TextMatches, AppError> {
        search::find_text(&self.pool(database), schema, text, limit_per_table).await
    }
}

#[async_trait]
impl SchemaDriver for Postgres {
    async fn graph(&self, database: &str, schema: &str) -> Result<SchemaGraph, AppError> {
        let lease = self.pool(database).begin().await?;
        let graph = graph::read(&lease, schema).await;
        lease.finish(graph).await
    }

    async fn structure(&self, table: TablePath<'_>) -> Result<Structure, AppError> {
        let lease = self.pool(table.database).begin().await?;
        let structure = structure::read(&lease, table).await;
        lease.finish(structure).await
    }
}
