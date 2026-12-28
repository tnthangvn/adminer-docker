use async_trait::async_trait;
use ig_core::{
    AppError, ArchiveContents, ByteSink, ByteSource, ExportRequest, ImportedRows, RowImport,
    SqlImport, SqlImportReport, TablePath, TransferDriver,
};
use tokio::{pin, select, sync::mpsc::channel, try_join};

use super::{
    Sqlite,
    connection::Access,
    export::{Output, Piece, export},
    import::{Feed, import_rows, import_sql},
};
use crate::transfer::{Recognised, Text};

const WAITING_CHUNKS: usize = 4;

#[async_trait]
impl TransferDriver for Sqlite {
    async fn export(
        &self,
        database: &str,
        request: &ExportRequest,
        sink: &mut dyn ByteSink,
    ) -> Result<(), AppError> {
        self.check_place(database, &request.scope.schema)?;
        let request = request.clone();
        let (sender, mut pieces) = channel(WAITING_CHUNKS);
        let work = self.file.run(Access::Read, move |connection| {
            export(connection, &request, Output::new(sender))
        });
        let pass_on = async {
            while let Some(piece) = pieces.recv().await {
                match piece {
                    Piece::File(name) => sink.start_file(&name).await?,
                    Piece::Data(data) => sink.write(data).await?,
                }
            }
            Ok(())
        };
        try_join!(work, pass_on)?;
        Ok(())
    }

    async fn import_sql(
        &self,
        database: &str,
        options: &SqlImport,
        source: &mut dyn ByteSource,
    ) -> Result<SqlImportReport, AppError> {
        self.check_place(database, &options.schema)?;
        let options = options.clone();
        let mut source = Recognised::text(source).await?;
        let (feed, reading) = feed(&mut source);
        let work = self
            .file
            .run_steps(Access::Unwrapped, move |connection, steps| {
                import_sql(connection, steps, &options, feed)
            });
        finish(work, reading).await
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
        self.check_place(table.database, table.schema)?;
        let name = table.table.to_owned();
        let options = *options;
        let (feed, reading) = feed(source);
        let work = self
            .file
            .run_steps(Access::Write, move |connection, steps| {
                import_rows(connection, steps, &name, &options, feed)
            });
        let rows = finish(work, reading).await?;
        Ok(ImportedRows { rows })
    }
}

fn feed(source: &mut dyn ByteSource) -> (Feed, impl Future<Output = ()> + Send) {
    let (sender, receiver) = channel(WAITING_CHUNKS);
    let reading = async move {
        let mut text = Text::new(source);
        loop {
            let chunk = text.next().await;
            let is_last = !matches!(chunk, Ok(Some(_)));
            if sender.send(chunk).await.is_err() || is_last {
                return;
            }
        }
    };
    (Feed(receiver), reading)
}

async fn finish<T>(
    work: impl Future<Output = Result<T, AppError>>,
    reading: impl Future<Output = ()>,
) -> Result<T, AppError> {
    pin!(work);
    select! {
        result = &mut work => result,
        () = reading => work.await,
    }
}
