mod actions;
mod alter;
mod browse;
mod column;
mod condition;
mod create;
mod delete;
mod errors;
mod export;
mod files;
mod grants;
mod graph;
mod import;
mod link;
mod new_database;
mod plugin;
mod pool;
mod query;
mod relation;
mod rows;
mod search;
mod session;
mod split;
mod structure;
mod value;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};

use async_trait::async_trait;
use bytes::Bytes;
use ig_core::{
    ActionKind, ActionResults, Affected, AlterDriver, AppError, AppliedTableChange,
    ApprovedDatabase, ApprovedTableChange, ArchiveContents, ByteSink, ByteSource, CellPath,
    ColumnTypes, Database, DatabaseDraft, DatabaseDriver, DatabaseError, DatabaseOptions,
    DatabasePreview, DatabaseSize, ErrorCode, ExportRequest, FileVersion, Filter, ImportedRows,
    InsertedRow, RowCells, RowCount, RowDriver, RowImport, RowKey, RowPage, RowSearch, RowUpdate,
    RowValues, Schema, SchemaDriver, SchemaGraph, SqlDriver, SqlImport, SqlImportReport, Structure,
    Table, TableAction, TableChange, TableChangePreview, TableColumns, TableMove, TablePath,
    TextMatches, TransferDriver,
};

use self::{
    link::Link,
    pool::{Connection, Lease, Pool},
    relation::Relation,
    session::Session,
};
use crate::{
    Dialer, Driver, Login,
    address::ServerAddress,
    transfer::{Recognised, RunningQueries},
};

const DEFAULT_PORT: u16 = 3306;
const SCHEMA: &str = "-";

struct Mysql {
    link: Link,
    login_database: Option<String>,
    pools: Mutex<HashMap<Option<String>, Arc<Pool>>>,
    queries: RunningQueries,
}

pub async fn open(
    mut login: Login,
    dialer: Option<Arc<dyn Dialer>>,
) -> Result<crate::Session, AppError> {
    let address = ServerAddress::parse(&login.server, DEFAULT_PORT)?;
    let server = address.to_string();
    let login_database = login.database.take();
    let link = Link::new(address, login, dialer);
    let link_to_database = link.for_database(login_database.as_deref());
    let connection = Connection::open(&link_to_database).await?;
    let pool = Pool::new(link_to_database, Some(connection));
    Ok(crate::Session {
        server,
        driver: Driver::Sql(Arc::new(Mysql {
            link,
            pools: Mutex::new(HashMap::from([(login_database.clone(), pool)])),
            login_database,
            queries: RunningQueries::default(),
        })),
    })
}

impl Mysql {
    fn pool(&self, database: Option<&str>) -> Arc<Pool> {
        self.pools
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(database.map(str::to_owned))
            .or_insert_with(|| Pool::new(self.link.for_database(database), None))
            .clone()
    }

    async fn home(&self) -> Result<Lease, AppError> {
        let login_database = self.login_database.as_deref();
        match self.pool(login_database).begin().await {
            Err(AppError {
                code: ErrorCode::DatabaseNotFound | ErrorCode::QueryFailed,
                ..
            }) if login_database.is_some() => self.pool(None).begin().await,
            result => result,
        }
    }

    fn table_pool(&self, table: TablePath<'_>) -> Result<Arc<Pool>, AppError> {
        self.schema_pool(table.database, table.schema)
    }

    fn schema_pool(&self, database: &str, schema: &str) -> Result<Arc<Pool>, AppError> {
        if schema == SCHEMA {
            Ok(self.pool(Some(database)))
        } else {
            Err(ErrorCode::TableNotFound.into())
        }
    }
}

#[async_trait]
impl SqlDriver for Mysql {
    async fn wait_until_connected(&self) {
        self.link.settled().await;
    }

    async fn databases(&self) -> Result<Vec<Database>, AppError> {
        let mut lease = self.home().await?;
        let databases = browse::databases(&mut lease).await;
        lease.finish(databases).await
    }

    async fn database_sizes(&self) -> Result<Vec<DatabaseSize>, AppError> {
        let mut lease = self.home().await?;
        let sizes = browse::database_sizes(&mut lease).await;
        lease.finish(sizes).await
    }

    async fn delete_database(
        &self,
        name: &str,
        close_connections: bool,
    ) -> Result<(), DatabaseError> {
        let mut lease = self.pool(None).begin_unwrapped().await?;
        let work = async {
            delete::check(&mut lease, name).await?;
            let _closed = self.pool(Some(name)).close().await;
            delete::run(&mut lease, name, close_connections).await?;
            pool::lock(&self.pools).remove(&Some(name.to_owned()));
            Ok(())
        };
        let deleted = work.await;
        lease.release();
        deleted
    }

    async fn schemas(&self, database: &str) -> Result<Vec<Schema>, AppError> {
        let mut lease = self.pool(Some(database)).begin().await?;
        let schemas = browse::schemas(&mut lease, database).await;
        lease.finish(schemas).await
    }

    async fn tables(&self, database: &str, schema: &str) -> Result<Vec<Table>, AppError> {
        if schema != SCHEMA {
            return Ok(Vec::new());
        }
        let mut lease = self.pool(Some(database)).begin().await?;
        let tables = browse::tables(&mut lease, database).await;
        lease.finish(tables).await
    }
}

#[async_trait]
impl DatabaseDriver for Mysql {
    async fn database_options(&self) -> Result<DatabaseOptions, AppError> {
        let mut lease = self.home().await?;
        let options = new_database::options(&mut lease).await;
        lease.finish(options).await
    }

    async fn preview_database(&self, draft: &DatabaseDraft) -> Result<DatabasePreview, AppError> {
        let statement = new_database::statement(draft)?;
        Ok(DatabasePreview { statement })
    }

    async fn create_database(&self, approved: &ApprovedDatabase) -> Result<Database, AppError> {
        let statement = new_database::statement(&approved.draft)?;
        if statement != approved.expected_statement {
            return Err(ErrorCode::DatabaseChanged.into());
        }
        let mut lease = self.pool(None).begin_unwrapped().await?;
        let created = new_database::run(&mut lease, &approved.draft.name, &statement).await;
        lease.release();
        created
    }
}

#[async_trait]
impl RowDriver for Mysql {
    async fn columns(&self, table: TablePath<'_>) -> Result<TableColumns, AppError> {
        let mut lease = self.table_pool(table)?.begin().await?;
        let relation = Relation::find(&mut lease, table).await;
        Ok(lease.finish(relation).await?.into())
    }

    async fn search_rows(
        &self,
        table: TablePath<'_>,
        search: &RowSearch,
    ) -> Result<RowPage, AppError> {
        let mut lease = self.table_pool(table)?.begin().await?;
        let page = rows::search(&mut lease, table, search).await;
        lease.finish(page).await
    }

    async fn count_rows(
        &self,
        table: TablePath<'_>,
        filters: &[Filter],
    ) -> Result<RowCount, AppError> {
        let mut lease = self.table_pool(table)?.begin().await?;
        let count = rows::count(&mut lease, table, filters).await;
        lease.finish(count).await
    }

    async fn get_row(&self, table: TablePath<'_>, key: &RowKey) -> Result<RowCells, AppError> {
        let mut lease = self.table_pool(table)?.begin().await?;
        let cells = files::row(&mut lease, table, key).await;
        lease.finish(cells).await
    }

    async fn get_row_start(
        &self,
        table: TablePath<'_>,
        key: &RowKey,
        binary_limit: u32,
    ) -> Result<RowCells, AppError> {
        let mut lease = self.table_pool(table)?.begin().await?;
        let cells = files::row_start(&mut lease, table, key, binary_limit).await;
        lease.finish(cells).await
    }

    async fn file_version(&self, cell: CellPath<'_>) -> Result<FileVersion, AppError> {
        let mut lease = self.table_pool(cell.table)?.begin().await?;
        let version = files::version(&mut lease, cell).await;
        lease.finish(version).await
    }

    async fn read_file(&self, cell: CellPath<'_>, sink: &mut dyn ByteSink) -> Result<(), AppError> {
        let link = self.link.for_database(Some(cell.table.database));
        let mut session = Session::open_guarded(link, cell.table.schema).await?;
        files::read(&mut session, cell, sink).await?;
        session.close().await;
        Ok(())
    }

    async fn write_file(
        &self,
        cell: CellPath<'_>,
        version: &str,
        content: Bytes,
    ) -> Result<Affected, AppError> {
        let mut lease = self.table_pool(cell.table)?.begin().await?;
        let written = files::write(&mut lease, cell, version, content).await;
        lease.finish(written).await
    }

    async fn insert_row(
        &self,
        table: TablePath<'_>,
        values: &RowValues,
    ) -> Result<InsertedRow, AppError> {
        let mut lease = self.table_pool(table)?.begin().await?;
        let inserted = rows::insert(&mut lease, table, values).await;
        lease.finish(inserted).await
    }

    async fn update_rows(
        &self,
        table: TablePath<'_>,
        update: &RowUpdate,
    ) -> Result<Affected, AppError> {
        let mut lease = self.table_pool(table)?.begin().await?;
        let affected = rows::update(&mut lease, table, update).await;
        lease.finish(affected).await
    }

    async fn delete_rows(
        &self,
        table: TablePath<'_>,
        keys: &[RowKey],
    ) -> Result<Affected, AppError> {
        let mut lease = self.table_pool(table)?.begin().await?;
        let affected = rows::delete(&mut lease, table, keys).await;
        lease.finish(affected).await
    }

    async fn run_table_action(
        &self,
        database: &str,
        schema: &str,
        action: &TableAction,
    ) -> Result<ActionResults, AppError> {
        let mut lease = self
            .schema_pool(database, schema)?
            .begin_unwrapped()
            .await?;
        let results = match action.action {
            ActionKind::Vacuum | ActionKind::Analyze => {
                actions::maintain(&mut lease, database, action).await
            }
            _ => actions::change(&mut lease, database, action).await,
        }?;
        lease.release();
        Ok(results)
    }

    async fn find_text(
        &self,
        database: &str,
        schema: &str,
        text: &str,
        limit_per_table: u32,
    ) -> Result<TextMatches, AppError> {
        let pool = self.schema_pool(database, schema)?;
        search::find_text(&pool, database, text, limit_per_table).await
    }
}

#[async_trait]
impl SchemaDriver for Mysql {
    async fn graph(&self, database: &str, schema: &str) -> Result<SchemaGraph, AppError> {
        let mut lease = self.schema_pool(database, schema)?.begin().await?;
        let graph = graph::read(&mut lease, database).await;
        lease.finish(graph).await
    }

    async fn structure(&self, table: TablePath<'_>) -> Result<Structure, AppError> {
        let mut lease = self.table_pool(table)?.begin().await?;
        let structure = structure::describe(&mut lease, table).await;
        lease.finish(structure).await
    }
}

#[async_trait]
impl AlterDriver for Mysql {
    async fn column_types(&self, _: &str) -> Result<ColumnTypes, AppError> {
        Ok(alter::column_types())
    }

    async fn preview_table_change(
        &self,
        database: &str,
        schema: &str,
        change: &TableChange,
    ) -> Result<TableChangePreview, AppError> {
        let mut lease = self.schema_pool(database, schema)?.begin().await?;
        let preview = alter::preview(&mut lease, database, change).await;
        lease.finish(preview).await
    }

    async fn apply_table_change(
        &self,
        database: &str,
        schema: &str,
        approved: &ApprovedTableChange,
    ) -> Result<AppliedTableChange, AppError> {
        let mut lease = self.schema_pool(database, schema)?.begin().await?;
        let applied = alter::apply(&mut lease, database, approved).await;
        lease.finish(applied).await
    }

    async fn move_tables(&self, _: &str, _: &str, _: &TableMove) -> Result<(), AppError> {
        Err(ErrorCode::Unsupported.into())
    }

    async fn create_schema(&self, _: &str, _: &str) -> Result<(), AppError> {
        Err(ErrorCode::Unsupported.into())
    }

    async fn drop_schema(&self, _: &str, _: &str, _: bool) -> Result<(), AppError> {
        Err(ErrorCode::Unsupported.into())
    }
}

#[async_trait]
impl TransferDriver for Mysql {
    async fn export(
        &self,
        database: &str,
        request: &ExportRequest,
        sink: &mut dyn ByteSink,
    ) -> Result<(), AppError> {
        let link = self.link.for_database(Some(database));
        let mut session = Session::open_guarded(link, &request.scope.schema).await?;
        export::export(&mut session, database, request, sink).await?;
        session.close().await;
        Ok(())
    }

    async fn import_sql(
        &self,
        database: &str,
        options: &SqlImport,
        source: &mut dyn ByteSource,
    ) -> Result<SqlImportReport, AppError> {
        let mut source = Recognised::text(source).await?;
        let link = self.link.for_database(Some(database));
        let mut session = Session::open(link, Some(&options.schema)).await?;
        let report = import::import_sql(&mut session, options, &mut source).await?;
        session.close().await;
        Ok(report)
    }

    async fn read_archive(
        &self,
        source: &mut dyn ByteSource,
    ) -> Result<Option<ArchiveContents>, AppError> {
        Recognised::text(source).await?;
        Ok(None)
    }

    async fn import_rows(
        &self,
        table: TablePath<'_>,
        options: &RowImport,
        source: &mut dyn ByteSource,
    ) -> Result<ImportedRows, AppError> {
        let link = self.link.for_database(Some(table.database));
        let mut session = Session::open_guarded(link, table.schema).await?;
        let rows = import::import_rows(&mut session, table, options, source).await?;
        session.close().await;
        Ok(ImportedRows { rows })
    }
}
