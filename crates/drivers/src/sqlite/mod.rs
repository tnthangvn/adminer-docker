mod actions;
mod alter;
mod browse;
mod condition;
mod connection;
mod definition;
mod errors;
mod export;
mod file;
mod graph;
mod import;
mod query;
mod relation;
mod rows;
mod search;
mod split;
mod structure;
mod transfer;
mod value;

use std::{env, path::PathBuf, sync::Arc};

use async_trait::async_trait;
use bytes::Bytes;
use ig_core::{
    ActionKind, ActionResults, Affected, AlterDriver, AppError, AppliedTableChange,
    ApprovedTableChange, ByteSink, CellPath, ColumnTypes, Database, DatabaseDriver, DatabaseError,
    DatabaseSize, ErrorCode, FileVersion, Filter, InsertedRow, RowCells, RowCount, RowDriver,
    RowKey, RowPage, RowSearch, RowUpdate, RowValues, Schema, SchemaDriver, SchemaGraph, SqlDriver,
    Structure, Table, TableAction, TableChange, TableChangePreview, TableColumns, TableMove,
    TablePath, TextMatches,
};
use rusqlite::Connection;
use tokio::{sync::mpsc::channel, try_join};

use self::{
    connection::{Access, File},
    errors::from_sqlite,
    relation::Relation,
};
use crate::{
    Dialer, Driver, Login, Session,
    common::{refusal, same_result},
    transfer::RunningQueries,
};

const DATABASE: &str = "main";
const SCHEMA: &str = "-";
const WAITING_CHUNKS: usize = 4;

struct Sqlite {
    file: File,
    queries: RunningQueries,
}

pub async fn open(login: Login, dialer: Option<Arc<dyn Dialer>>) -> Result<Session, AppError> {
    if dialer.is_some() {
        return Err(ErrorCode::RequestInvalid.into());
    }
    let server = login.server.trim().to_owned();
    let file = File::new(locate(&server)?);
    file.run(Access::Read, |connection| {
        connection
            .query_row("SELECT count(*) FROM sqlite_schema", [], |_| Ok(()))
            .map_err(from_sqlite)
    })
    .await?;
    Ok(Session {
        server,
        driver: Driver::Sql(Arc::new(Sqlite {
            file,
            queries: RunningQueries::default(),
        })),
    })
}

pub fn locate(server: &str) -> Result<PathBuf, AppError> {
    if server.is_empty() || server.contains('\0') {
        return Err(ErrorCode::RequestInvalid.into());
    }
    let in_home = server
        .strip_prefix("~/")
        .or_else(|| server.strip_prefix("~\\").filter(|_| cfg!(windows)));
    let path = match in_home {
        Some(rest) => env::home_dir().ok_or(ErrorCode::FileNotFound)?.join(rest),
        None => PathBuf::from(server),
    };
    if !path.is_absolute() {
        return Err(ErrorCode::FileNotFound.into());
    }
    Ok(path)
}

fn check_database(database: &str) -> Result<(), AppError> {
    if database == DATABASE {
        Ok(())
    } else {
        Err(ErrorCode::DatabaseNotFound.into())
    }
}

impl Sqlite {
    fn check_place(&self, database: &str, schema: &str) -> Result<(), AppError> {
        check_database(database)?;
        check_schema(schema)
    }

    fn check_query_place(
        &self,
        database: Option<&str>,
        schema: Option<&str>,
    ) -> Result<(), AppError> {
        self.check_place(
            database.ok_or(ErrorCode::Unsupported)?,
            schema.unwrap_or(SCHEMA),
        )
    }

    async fn run<T: Send + 'static>(
        &self,
        database: &str,
        access: Access,
        work: impl FnOnce(&Connection) -> Result<T, AppError> + Send + 'static,
    ) -> Result<T, AppError> {
        check_database(database)?;
        self.file.run(access, work).await
    }

    async fn run_on<T: Send + 'static>(
        &self,
        path: TablePath<'_>,
        access: Access,
        work: impl FnOnce(&Connection, &str) -> Result<T, AppError> + Send + 'static,
    ) -> Result<T, AppError> {
        check_database(path.database)?;
        if path.schema != SCHEMA {
            return Err(ErrorCode::TableNotFound.into());
        }
        let table = path.table.to_owned();
        self.file
            .run(access, move |connection| work(connection, &table))
            .await
    }
}

fn check_schema(schema: &str) -> Result<(), AppError> {
    if schema == SCHEMA {
        Ok(())
    } else {
        Err(ErrorCode::TableNotFound.into())
    }
}

#[async_trait]
impl SqlDriver for Sqlite {
    async fn wait_until_connected(&self) {}

    async fn databases(&self) -> Result<Vec<Database>, AppError> {
        Ok(vec![Database {
            name: DATABASE.to_owned(),
            is_protected: true,
        }])
    }

    async fn database_sizes(&self) -> Result<Vec<DatabaseSize>, AppError> {
        Ok(Vec::new())
    }

    async fn delete_database(&self, _: &str, _: bool) -> Result<(), DatabaseError> {
        Err(ErrorCode::Unsupported.into())
    }

    async fn schemas(&self, database: &str) -> Result<Vec<Schema>, AppError> {
        let count = self.run(database, Access::Read, browse::count_tables);
        Ok(vec![Schema {
            name: SCHEMA.to_owned(),
            table_count: count.await?,
            is_default: true,
        }])
    }

    async fn tables(&self, database: &str, schema: &str) -> Result<Vec<Table>, AppError> {
        if schema != SCHEMA {
            check_database(database)?;
            return Ok(Vec::new());
        }
        self.run(database, Access::Read, browse::tables).await
    }
}

impl DatabaseDriver for Sqlite {}

#[async_trait]
impl RowDriver for Sqlite {
    async fn columns(&self, table: TablePath<'_>) -> Result<TableColumns, AppError> {
        let find = |connection: &Connection, table: &str| Relation::find(connection, table);
        Ok(self.run_on(table, Access::Read, find).await?.into())
    }

    async fn search_rows(
        &self,
        table: TablePath<'_>,
        search: &RowSearch,
    ) -> Result<RowPage, AppError> {
        let search = search.clone();
        self.run_on(table, Access::Read, move |connection, table| {
            rows::search(connection, table, &search)
        })
        .await
    }

    async fn count_rows(
        &self,
        table: TablePath<'_>,
        filters: &[Filter],
    ) -> Result<RowCount, AppError> {
        let filters = filters.to_vec();
        self.run_on(table, Access::Read, move |connection, table| {
            rows::count(connection, table, &filters)
        })
        .await
    }

    async fn get_row(&self, table: TablePath<'_>, key: &RowKey) -> Result<RowCells, AppError> {
        let key = key.clone();
        self.run_on(table, Access::Read, move |connection, table| {
            rows::get(connection, table, &key, usize::MAX)
        })
        .await
    }

    async fn get_row_start(
        &self,
        table: TablePath<'_>,
        key: &RowKey,
        binary_limit: u32,
    ) -> Result<RowCells, AppError> {
        let key = key.clone();
        self.run_on(table, Access::Read, move |connection, table| {
            rows::get(connection, table, &key, binary_limit as usize)
        })
        .await
    }

    async fn file_version(&self, cell: CellPath<'_>) -> Result<FileVersion, AppError> {
        let (key, column) = (cell.key.clone(), cell.column.to_owned());
        self.run_on(cell.table, Access::Read, move |connection, table| {
            file::version(connection, table, &key, &column)
        })
        .await
    }

    async fn read_file(&self, cell: CellPath<'_>, sink: &mut dyn ByteSink) -> Result<(), AppError> {
        let (key, column) = (cell.key.clone(), cell.column.to_owned());
        let (sender, mut chunks) = channel(WAITING_CHUNKS);
        let work = self.run_on(cell.table, Access::Read, move |connection, table| {
            file::read(connection, table, &key, &column, &sender)
        });
        let pass_on = async {
            sink.start_file(cell.column).await?;
            while let Some(chunk) = chunks.recv().await {
                sink.write(chunk).await?;
            }
            Ok(())
        };
        try_join!(work, pass_on)?;
        Ok(())
    }

    async fn write_file(
        &self,
        cell: CellPath<'_>,
        version: &str,
        content: Bytes,
    ) -> Result<Affected, AppError> {
        let (key, column) = (cell.key.clone(), cell.column.to_owned());
        let version = version.to_owned();
        self.run_on(cell.table, Access::Write, move |connection, table| {
            file::write(connection, table, &key, &column, &version, content)
        })
        .await
    }

    async fn insert_row(
        &self,
        table: TablePath<'_>,
        values: &RowValues,
    ) -> Result<InsertedRow, AppError> {
        let values = values.clone();
        self.run_on(table, Access::Write, move |connection, table| {
            rows::insert(connection, table, &values)
        })
        .await
    }

    async fn update_rows(
        &self,
        table: TablePath<'_>,
        update: &RowUpdate,
    ) -> Result<Affected, AppError> {
        let update = update.clone();
        self.run_on(table, Access::Write, move |connection, table| {
            rows::update(connection, table, &update)
        })
        .await
    }

    async fn delete_rows(
        &self,
        table: TablePath<'_>,
        keys: &[RowKey],
    ) -> Result<Affected, AppError> {
        let keys = keys.to_vec();
        self.run_on(table, Access::Write, move |connection, table| {
            rows::delete(connection, table, &keys)
        })
        .await
    }

    async fn run_table_action(
        &self,
        database: &str,
        schema: &str,
        action: &TableAction,
    ) -> Result<ActionResults, AppError> {
        check_schema(schema)?;
        let wanted = action.clone();
        if matches!(action.action, ActionKind::Vacuum | ActionKind::Analyze) {
            let maintain = move |connection: &Connection| actions::maintain(connection, &wanted);
            return self.run(database, Access::Unwrapped, maintain).await;
        }
        let change = move |connection: &Connection| actions::change(connection, &wanted);
        match self.run(database, Access::Write, change).await {
            Err(error) => Ok(same_result(action, Some(&refusal(error)?))),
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
        check_schema(schema)?;
        let text = text.to_owned();
        self.run(database, Access::Read, move |connection| {
            search::find_text(connection, &text, limit_per_table)
        })
        .await
    }
}

#[async_trait]
impl SchemaDriver for Sqlite {
    async fn graph(&self, database: &str, schema: &str) -> Result<SchemaGraph, AppError> {
        check_schema(schema)?;
        self.run(database, Access::Read, graph::read).await
    }

    async fn structure(&self, table: TablePath<'_>) -> Result<Structure, AppError> {
        self.run_on(table, Access::Read, structure::read).await
    }
}

#[async_trait]
impl AlterDriver for Sqlite {
    async fn column_types(&self, database: &str) -> Result<ColumnTypes, AppError> {
        check_database(database)?;
        Ok(alter::column_types())
    }

    async fn preview_table_change(
        &self,
        database: &str,
        schema: &str,
        change: &TableChange,
    ) -> Result<TableChangePreview, AppError> {
        check_schema(schema)?;
        let change = change.clone();
        self.run(database, Access::Read, move |connection| {
            alter::preview(connection, &change)
        })
        .await
    }

    async fn apply_table_change(
        &self,
        database: &str,
        schema: &str,
        approved: &ApprovedTableChange,
    ) -> Result<AppliedTableChange, AppError> {
        check_schema(schema)?;
        let approved = approved.clone();
        self.run(database, Access::Rebuild, move |connection| {
            alter::apply(connection, &approved)
        })
        .await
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_only_full_paths() {
        #[cfg(windows)]
        let (full, partial) = (
            [
                r"C:\data\boats.db",
                "C:/data/boats.db",
                r"\\nas\data\boats.db",
            ],
            ["boats.db", r"data\boats.db", "C:boats.db"],
        );
        #[cfg(not(windows))]
        let (full, partial) = (
            ["/data/boats.db", "/boats.db", "/data/ghi chú.db"],
            ["boats.db", "data/boats.db", r"C:\data\boats.db"],
        );

        for path in full {
            assert_eq!(locate(path).unwrap(), PathBuf::from(path));
        }
        for path in partial {
            assert_eq!(
                locate(path).unwrap_err().code,
                ErrorCode::FileNotFound,
                "{path}"
            );
        }
        assert!(locate("~/boats.db").unwrap().is_absolute());
        assert_eq!(locate(r"~\boats.db").is_ok(), cfg!(windows));
    }
}
