use async_trait::async_trait;
use ig_core::{
    AppError, ByteSink, ByteSource, ExportRequest, ImportedRows, RowImport, SqlImport,
    SqlImportReport, TablePath, TransferDriver,
};

use super::{Postgres, export, import, session::Session};

#[async_trait]
impl TransferDriver for Postgres {
    async fn export(
        &self,
        database: &str,
        request: &ExportRequest,
        sink: &mut dyn ByteSink,
    ) -> Result<(), AppError> {
        let session = Session::open(self.link.for_database(database)).await?;
        export::export(&session, request, sink).await?;
        session.close();
        Ok(())
    }

    async fn import_sql(
        &self,
        database: &str,
        options: &SqlImport,
        source: &mut dyn ByteSource,
    ) -> Result<SqlImportReport, AppError> {
        let session = Session::open(self.link.for_database(database)).await?;
        session.use_schema(&options.schema).await?;
        let report = import::import_sql(&session, options, source).await?;
        session.close();
        Ok(report)
    }

    async fn import_rows(
        &self,
        table: TablePath<'_>,
        options: &RowImport,
        source: &mut dyn ByteSource,
    ) -> Result<ImportedRows, AppError> {
        let session = Session::open(self.link.for_database(table.database)).await?;
        session.run("BEGIN").await?;
        let rows = import::import_rows(&session, table, options, source).await?;
        session.run("COMMIT").await?;
        session.close();
        Ok(ImportedRows { rows })
    }
}
