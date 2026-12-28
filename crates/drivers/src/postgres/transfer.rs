use async_trait::async_trait;
use ig_core::{
    AppError, ArchiveContents, ByteSink, ByteSource, ExportRequest, ExportScope, ImportedRows,
    LeftOut, RowImport, SqlImport, SqlImportReport, TablePath, TransferDriver,
};

use super::{Postgres, archive, export, import, session::Session};
use crate::transfer::{FileKind, Recognised};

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

    async fn left_out(&self, database: &str, scope: &ExportScope) -> Result<LeftOut, AppError> {
        let session = Session::open(self.link.for_database(database)).await?;
        let left_out = export::left_out(&session, scope).await?;
        session.close();
        Ok(left_out)
    }

    async fn import_sql(
        &self,
        database: &str,
        options: &SqlImport,
        source: &mut dyn ByteSource,
    ) -> Result<SqlImportReport, AppError> {
        let mut source = Recognised::read(source).await?;
        let session = Session::open(self.link.for_database(database)).await?;
        let report = match source.kind {
            FileKind::Archive => archive::restore(&session, options, &mut source).await?,
            FileKind::Text => {
                session.use_schema(&options.schema).await?;
                import::import_sql(&session, options, &mut source).await?
            }
        };
        session.close();
        Ok(report)
    }

    async fn read_archive(
        &self,
        source: &mut dyn ByteSource,
    ) -> Result<Option<ArchiveContents>, AppError> {
        archive::read_contents(source).await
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
