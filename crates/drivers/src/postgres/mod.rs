mod actions;
mod alter;
mod archive;
mod browse;
mod column;
mod condition;
mod contents;
mod ddl;
mod delete;
mod errors;
mod export;
mod file;
mod graph;
mod import;
mod link;
mod new_database;
mod pool;
mod query;
mod relation;
mod rows;
mod script;
mod search;
mod session;
mod split;
mod structure;
mod tls;
mod transfer;
mod volatility;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use async_trait::async_trait;
use bytes::Bytes;
use ig_core::{
    ActionKind, ActionResults, Affected, AlterDriver, AppError, AppliedTableChange,
    ApprovedDatabase, ApprovedTableChange, ByteSink, CellPath, ColumnTypes, Database,
    DatabaseDraft, DatabaseDriver, DatabaseError, DatabaseOptions, DatabasePreview, DatabaseSize,
    ErrorCode, FileVersion, Filter, InsertedRow, RowCells, RowCount, RowDriver, RowKey, RowPage,
    RowSearch, RowUpdate, RowValues, Schema, SchemaDriver, SchemaGraph, SqlDriver, Structure,
    Table, TableAction, TableChange, TableChangePreview, TableColumns, TableMove, TablePath,
    TextMatches,
};
use tokio_postgres::Config;

use self::{
    link::{Link, Via},
    pool::{Connection, Lease, Pool},
    relation::Relation,
};
use crate::{
    Dialer, Driver, Login, Session,
    address::ServerAddress,
    common::{refusal, same_result},
    transfer::RunningQueries,
};

const DEFAULT_PORT: u16 = 5432;
const FALLBACK_DATABASE: &str = "postgres";
const TEMPLATE_DATABASE: &str = "template1";
const APPLICATION_NAME: &str = "adminer-instrument";
const KEEPALIVE_IDLE: Duration = Duration::from_secs(30);
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(10);
const KEEPALIVE_RETRIES: u32 = 3;

struct Postgres {
    link: Link,
    login_database: String,
    pools: Mutex<HashMap<String, Arc<Pool>>>,
    queries: RunningQueries,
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
        driver: Driver::Sql(Arc::new(Postgres {
            link,
            pools: Mutex::new(HashMap::from([(login_database.clone(), pool)])),
            login_database,
            queries: RunningQueries::default(),
        })),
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

    async fn home(&self, avoided: Option<&str>) -> Result<Lease, AppError> {
        let mut refused = None;
        if avoided != Some(&*self.login_database) {
            match self.pool(&self.login_database).begin_unwrapped().await {
                Err(error) if refuses_database(&error) => refused = Some(error),
                result => return result,
            }
        }
        for database in [FALLBACK_DATABASE, TEMPLATE_DATABASE] {
            if avoided == Some(database) || database == self.login_database {
                continue;
            }
            let pool = Pool::new(self.link.for_database(database), None);
            match pool.begin_unwrapped().await {
                Err(error) if refuses_database(&error) => {
                    refused.get_or_insert(error);
                }
                result => return result,
            }
        }
        Err(refused.unwrap_or_else(|| ErrorCode::DatabaseNotFound.into()))
    }

    async fn home_database(&self) -> Result<String, AppError> {
        let lease = self.home(None).await?;
        let database = lease.database().to_owned();
        lease.finish_unwrapped().await?;
        Ok(database)
    }

    fn release_idle(&self) {
        for pool in pool::lock(&self.pools).values() {
            pool.release_idle();
        }
    }
}

fn refuses_database(error: &AppError) -> bool {
    matches!(
        error.code,
        ErrorCode::DatabaseNotFound | ErrorCode::QueryFailed
    )
}

#[async_trait]
impl SqlDriver for Postgres {
    async fn wait_until_connected(&self) {
        self.link.settled().await;
    }

    async fn databases(&self) -> Result<Vec<Database>, AppError> {
        let lease = self.home(None).await?;
        let databases = browse::databases(&lease).await?;
        lease.finish_unwrapped().await?;
        Ok(databases)
    }

    async fn database_sizes(&self) -> Result<Vec<DatabaseSize>, AppError> {
        let lease = self.home(None).await?;
        let sizes = browse::database_sizes(&lease).await?;
        lease.finish_unwrapped().await?;
        Ok(sizes)
    }

    async fn delete_database(
        &self,
        name: &str,
        close_connections: bool,
    ) -> Result<(), DatabaseError> {
        let lease = self.home(Some(name)).await?;
        let work = async {
            delete::check(&lease, name).await?;
            let _closed = self.pool(name).close().await;
            delete::run(&lease, name, close_connections).await?;
            pool::lock(&self.pools).remove(name);
            Ok(())
        };
        let deleted = work.await;
        let _ = lease.finish_unwrapped().await;
        deleted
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
impl DatabaseDriver for Postgres {
    async fn database_options(&self) -> Result<DatabaseOptions, AppError> {
        let lease = self.home(None).await?;
        let options = new_database::options(&lease).await?;
        lease.finish_unwrapped().await?;
        Ok(options)
    }

    async fn preview_database(&self, draft: &DatabaseDraft) -> Result<DatabasePreview, AppError> {
        new_database::check_name(&draft.name)?;
        if !new_database::changes_locale(draft) {
            let statement = new_database::write(draft, false);
            return Ok(DatabasePreview { statement });
        }
        let lease = self.home(None).await?;
        let statement = new_database::statement(&lease, draft).await?;
        lease.finish_unwrapped().await?;
        Ok(DatabasePreview { statement })
    }

    async fn create_database(&self, approved: &ApprovedDatabase) -> Result<Database, AppError> {
        let draft = &approved.draft;
        new_database::check_name(&draft.name)?;
        let template = new_database::template_of(draft);
        let lease = match self.home(Some(template)).await {
            Err(error) if refuses_database(&error) => self.home(None).await?,
            lease => lease?,
        };
        let work = async {
            let statement = new_database::statement(&lease, draft).await?;
            if statement != approved.expected_statement {
                return Err(ErrorCode::DatabaseChanged.into());
            }
            let _closed = self.pool(template).close().await;
            new_database::run(&lease, &statement).await
        };
        let created = work.await;
        let _ = lease.finish_unwrapped().await;
        created.map(|()| Database {
            name: draft.name.clone(),
            is_protected: false,
        })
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
        let cells = rows::get(&lease, table, key, None).await;
        lease.finish(cells).await
    }

    async fn get_row_start(
        &self,
        table: TablePath<'_>,
        key: &RowKey,
        binary_limit: u32,
    ) -> Result<RowCells, AppError> {
        let lease = self.pool(table.database).begin().await?;
        let cells = rows::get(&lease, table, key, Some(binary_limit)).await;
        lease.finish(cells).await
    }

    async fn file_version(&self, cell: CellPath<'_>) -> Result<FileVersion, AppError> {
        let lease = self.pool(cell.table.database).begin().await?;
        let version = file::version(&lease, cell).await;
        lease.finish(version).await
    }

    async fn read_file(&self, cell: CellPath<'_>, sink: &mut dyn ByteSink) -> Result<(), AppError> {
        let link = self.link.for_database(cell.table.database);
        let session = session::Session::open(link).await?;
        file::read(&session, cell, sink).await?;
        session.close();
        Ok(())
    }

    async fn write_file(
        &self,
        cell: CellPath<'_>,
        version: &str,
        content: Bytes,
    ) -> Result<Affected, AppError> {
        let lease = self.pool(cell.table.database).begin().await?;
        let written = file::write(&lease, cell, version, content).await;
        lease.finish(written).await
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
                let message = refusal(error)?;
                Ok(same_result(action, Some(&message)))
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

#[async_trait]
impl AlterDriver for Postgres {
    async fn column_types(&self, database: &str) -> Result<ColumnTypes, AppError> {
        let lease = self.pool(database).begin().await?;
        let types = alter::column_types(&lease).await;
        lease.finish(types).await
    }

    async fn preview_table_change(
        &self,
        database: &str,
        schema: &str,
        change: &TableChange,
    ) -> Result<TableChangePreview, AppError> {
        let lease = self.pool(database).begin().await?;
        let preview = alter::preview(&lease, database, schema, change).await;
        lease.finish(preview).await
    }

    async fn apply_table_change(
        &self,
        database: &str,
        schema: &str,
        approved: &ApprovedTableChange,
    ) -> Result<AppliedTableChange, AppError> {
        let lease = self.pool(database).begin().await?;
        let applied = alter::apply(&lease, database, schema, approved).await;
        lease.finish(applied).await
    }

    async fn move_tables(
        &self,
        database: &str,
        schema: &str,
        request: &TableMove,
    ) -> Result<(), AppError> {
        let lease = self.pool(database).begin().await?;
        let moved = alter::move_tables(&lease, schema, request).await;
        lease.finish(moved).await
    }

    async fn create_schema(&self, database: &str, schema: &str) -> Result<(), AppError> {
        let lease = self.pool(database).begin().await?;
        let created = alter::create_schema(&lease, schema).await;
        lease.finish(created).await
    }

    async fn drop_schema(
        &self,
        database: &str,
        schema: &str,
        cascade: bool,
    ) -> Result<(), AppError> {
        let lease = self.pool(database).begin().await?;
        let dropped = alter::drop_schema(&lease, schema, cascade).await;
        lease.finish(dropped).await
    }
}
