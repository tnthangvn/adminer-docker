use std::{
    collections::HashMap,
    mem,
    sync::{Mutex, MutexGuard, PoisonError},
};

use bytes::{Bytes, BytesMut};
#[cfg(any(feature = "mysql", feature = "postgres"))]
use ig_core::ByteSink;
#[cfg(any(feature = "postgres", feature = "sqlite"))]
use ig_core::ImportProgress;
use ig_core::{AppError, ByteSource, ErrorCode, SqlImportError, SqlImportReport};
use tokio::sync::oneshot;

const BYTE_ORDER_MARK: &[u8] = b"\xEF\xBB\xBF";
const MAX_ERRORS: usize = 100;
#[cfg(any(feature = "mysql", feature = "postgres", feature = "sqlite"))]
pub const ONLY_FILTERED: &str = "-- Only the filtered rows\n";
#[cfg(any(feature = "mysql", feature = "postgres"))]
const CHUNK_BYTES: usize = 64 * 1024;
#[cfg(any(feature = "postgres", feature = "sqlite"))]
pub const SKIPPED_CONTROL: &str = "skipped, because everything already runs in one transaction";
#[cfg(any(feature = "postgres", feature = "sqlite"))]
pub const ENDS_THE_TRANSACTION: &str =
    "everything runs in one transaction and this statement ends it, so all changes were undone";
#[cfg(any(feature = "postgres", feature = "sqlite"))]
pub const LEFT_OPEN: &str = "the file ends inside a transaction, so its changes were undone";
#[cfg(any(feature = "postgres", feature = "sqlite"))]
pub const UNDONE: &str = "the transaction ended here and its changes were undone";

#[derive(Default)]
pub struct RunningQueries(Mutex<HashMap<String, oneshot::Sender<()>>>);

pub struct RunningQuery<'a> {
    queries: &'a RunningQueries,
    id: &'a str,
}

impl RunningQueries {
    pub fn start<'a>(&'a self, id: &'a str) -> (RunningQuery<'a>, oneshot::Receiver<()>) {
        let (cancel, cancelled) = oneshot::channel();
        self.lock().insert(id.to_owned(), cancel);
        (RunningQuery { queries: self, id }, cancelled)
    }

    pub fn cancel(&self, id: &str) {
        if let Some(cancel) = self.lock().remove(id) {
            let _ = cancel.send(());
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, oneshot::Sender<()>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for RunningQuery<'_> {
    fn drop(&mut self) {
        self.queries.lock().remove(self.id);
    }
}

pub struct Text<'a> {
    source: &'a mut dyn ByteSource,
    is_start: bool,
}

impl<'a> Text<'a> {
    pub fn new(source: &'a mut dyn ByteSource) -> Self {
        Self {
            source,
            is_start: true,
        }
    }

    pub async fn next(&mut self) -> Result<Option<Bytes>, AppError> {
        if !self.is_start {
            return self.source.next().await;
        }
        self.is_start = false;
        let mut start = BytesMut::new();
        while start.len() < BYTE_ORDER_MARK.len()
            && let Some(chunk) = self.source.next().await?
        {
            start.extend_from_slice(&chunk);
        }
        let mut start = start.freeze();
        if start.starts_with(BYTE_ORDER_MARK) {
            start = start.slice(BYTE_ORDER_MARK.len()..);
        }
        Ok(Some(start))
    }
}

pub struct WholeText(Option<Bytes>);

impl WholeText {
    pub fn new(text: &str) -> Self {
        Self(Some(Bytes::copy_from_slice(text.as_bytes())))
    }
}

#[async_trait::async_trait]
impl ByteSource for WholeText {
    async fn next(&mut self) -> Result<Option<Bytes>, AppError> {
        Ok(self.0.take())
    }
}

pub fn unreadable(message: impl Into<String>) -> AppError {
    AppError::with_message(ErrorCode::ImportUnreadable, message)
}

pub fn record(report: &mut SqlImportReport, line: u64, outcome: Result<(), String>) {
    report.statements += 1;
    if let Err(message) = outcome {
        report.failed += 1;
        if report.errors.len() < MAX_ERRORS {
            report.errors.push(SqlImportError {
                statement: report.statements,
                line,
                message,
            });
        }
    }
}

#[cfg(any(feature = "postgres", feature = "sqlite"))]
#[derive(Default)]
pub struct Saved {
    count: u64,
    pending: u64,
}

#[cfg(any(feature = "postgres", feature = "sqlite"))]
impl Saved {
    pub fn add(&mut self) {
        self.pending += 1;
    }

    pub fn keep(&mut self) {
        self.count += mem::take(&mut self.pending);
    }

    pub fn undo(&mut self) {
        self.pending = 0;
    }

    pub fn explain(&self, error: AppError, report: &SqlImportReport) -> AppError {
        if error.code != ErrorCode::ImportUnreadable {
            return error;
        }
        error.with_progress(ImportProgress {
            statements: report.statements,
            saved: self.count,
        })
    }
}

pub struct CsvRow {
    pub line: u64,
    pub cells: Vec<Option<String>>,
}

pub struct CsvReader {
    delimiter: u8,
    line: u64,
    row_line: u64,
    cells: Vec<Option<String>>,
    cell: Vec<u8>,
    is_quoted: bool,
    has_quotes: bool,
    has_started: bool,
    follows_quote: bool,
    follows_return: bool,
}

impl CsvReader {
    pub fn new(delimiter: u8) -> Self {
        Self {
            delimiter,
            line: 1,
            row_line: 1,
            cells: Vec::new(),
            cell: Vec::new(),
            is_quoted: false,
            has_quotes: false,
            has_started: false,
            follows_quote: false,
            follows_return: false,
        }
    }

    pub fn read(&mut self, chunk: &[u8]) -> Result<Vec<CsvRow>, AppError> {
        let mut rows = Vec::new();
        for &byte in chunk {
            let follows_return = mem::take(&mut self.follows_return);
            let ends_line = byte == b'\r' || byte == b'\n' && !follows_return;
            if byte == b'\n' && follows_return && !self.is_quoted {
                continue;
            }
            self.follows_return = byte == b'\r';
            let follows_quote = mem::take(&mut self.follows_quote);
            if ends_line {
                self.line += 1;
            }
            if self.is_quoted {
                self.has_started = true;
                if byte == b'"' {
                    self.is_quoted = false;
                    self.follows_quote = true;
                } else {
                    self.cell.push(byte);
                }
            } else if byte == b'"' {
                self.has_started = true;
                self.has_quotes = true;
                self.is_quoted = true;
                if follows_quote {
                    self.cell.push(byte);
                }
            } else if byte == self.delimiter {
                self.has_started = true;
                self.finish_cell()?;
            } else if ends_line {
                rows.push(self.finish_row()?);
            } else {
                self.has_started = true;
                self.cell.push(byte);
            }
        }
        Ok(rows)
    }

    pub fn finish(&mut self) -> Result<Option<CsvRow>, AppError> {
        if self.is_quoted {
            let line = self.row_line;
            return Err(unreadable(format!("line {line}: a quote is never closed")));
        }
        if self.has_started {
            self.finish_row().map(Some)
        } else {
            Ok(None)
        }
    }

    fn finish_cell(&mut self) -> Result<(), AppError> {
        let is_null = self.cell.is_empty() && !mem::take(&mut self.has_quotes);
        self.has_quotes = false;
        let line = self.row_line;
        let cell = String::from_utf8(mem::take(&mut self.cell))
            .map_err(|_| unreadable(format!("line {line}: the text is not UTF-8")))?;
        self.cells.push((!is_null).then_some(cell));
        Ok(())
    }

    fn finish_row(&mut self) -> Result<CsvRow, AppError> {
        self.finish_cell()?;
        self.has_started = false;
        Ok(CsvRow {
            line: mem::replace(&mut self.row_line, self.line),
            cells: mem::take(&mut self.cells),
        })
    }
}

pub fn write_csv_cell(cell: Option<&str>, delimiter: u8, output: &mut Vec<u8>) {
    let Some(text) = cell else {
        return;
    };
    let needs_quotes = |byte: u8| byte == delimiter || matches!(byte, b'"' | b'\n' | b'\r');
    if !matches!(text, "" | "\\.") && !text.bytes().any(needs_quotes) {
        output.extend_from_slice(text.as_bytes());
        return;
    }
    output.push(b'"');
    for byte in text.bytes() {
        if byte == b'"' {
            output.push(byte);
        }
        output.push(byte);
    }
    output.push(b'"');
}

pub fn write_json_text(text: &str, output: &mut Vec<u8>) {
    output.push(b'"');
    for character in text.chars() {
        match character {
            '"' => output.extend_from_slice(b"\\\""),
            '\\' => output.extend_from_slice(b"\\\\"),
            '\n' => output.extend_from_slice(b"\\n"),
            '\r' => output.extend_from_slice(b"\\r"),
            '\t' => output.extend_from_slice(b"\\t"),
            '\0'..'\x20' => {
                let code = u32::from(character);
                output.extend_from_slice(format!("\\u{code:04x}").as_bytes());
            }
            _ => output.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes()),
        }
    }
    output.push(b'"');
}

#[cfg(any(feature = "mysql", feature = "postgres"))]
pub struct Output<'a> {
    pub sink: &'a mut dyn ByteSink,
    buffer: BytesMut,
}

#[cfg(any(feature = "mysql", feature = "postgres"))]
impl<'a> Output<'a> {
    pub fn new(sink: &'a mut dyn ByteSink) -> Self {
        Self {
            sink,
            buffer: BytesMut::new(),
        }
    }

    pub async fn statement(&mut self, statement: &str) -> Result<(), AppError> {
        self.write(statement.as_bytes()).await?;
        self.write(b"\n\n").await
    }

    pub async fn write(&mut self, bytes: &[u8]) -> Result<(), AppError> {
        self.buffer.extend_from_slice(bytes);
        if self.buffer.len() >= CHUNK_BYTES {
            self.flush().await?;
        }
        Ok(())
    }

    pub async fn flush(&mut self) -> Result<(), AppError> {
        let bytes = mem::take(&mut self.buffer).freeze();
        self.sink.write(bytes).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Rows = Vec<(u64, Vec<Option<String>>)>;

    fn read(text: &str, delimiter: u8, size: usize) -> Result<Rows, AppError> {
        let mut reader = CsvReader::new(delimiter);
        let mut rows = Vec::new();
        for chunk in text.as_bytes().chunks(size) {
            rows.extend(reader.read(chunk)?);
        }
        rows.extend(reader.finish()?);
        Ok(rows.into_iter().map(|row| (row.line, row.cells)).collect())
    }

    #[test]
    fn reads_rows_in_chunks_of_any_size() {
        let text = "a,\"b \"\"c\"\"\nđ\",,\"\"\r\n1,2\r\n\n\"\"\rlast,\"x\"y";
        let cell = |text: &str| Some(text.to_owned());
        let expected = vec![
            (1, vec![cell("a"), cell("b \"c\"\nđ"), None, cell("")]),
            (3, vec![cell("1"), cell("2")]),
            (4, vec![None]),
            (5, vec![cell("")]),
            (6, vec![cell("last"), cell("xy")]),
        ];

        for size in 1..text.len() {
            assert_eq!(read(text, b',', size).unwrap(), expected, "{size}");
        }
        let expected = vec![(1, vec![cell("a,b"), None])];
        assert_eq!(read("a,b\t\n", b'\t', 9).unwrap(), expected);
        assert_eq!(read("", b',', 9).unwrap(), []);
    }

    #[test]
    fn refuses_unreadable_rows() {
        let message = |text| read(text, b',', 9).unwrap_err().message.unwrap();
        assert_eq!(message("a\n\"b\nc"), "line 2: a quote is never closed");

        let error = CsvReader::new(b',').read(b"\xff\n").err().unwrap();
        assert_eq!(error.code, ErrorCode::ImportUnreadable);
    }

    #[test]
    fn writes_cells_that_read_back_the_same() {
        let cells = [
            None,
            Some(""),
            Some("a b"),
            Some("a,b"),
            Some("\"quoted\"\r\n"),
            Some("đủ"),
            Some("\\."),
            Some("\\.x"),
        ];
        let mut text = Vec::new();
        for (index, cell) in cells.into_iter().enumerate() {
            if index > 0 {
                text.push(b',');
            }
            write_csv_cell(cell, b',', &mut text);
        }
        let text = String::from_utf8(text).unwrap();
        assert_eq!(
            text,
            ",\"\",a b,\"a,b\",\"\"\"quoted\"\"\r\n\",đủ,\"\\.\",\\.x"
        );

        let rows = read(&text, b',', 3).unwrap();
        let expected: Vec<_> = cells.map(|cell| cell.map(str::to_owned)).to_vec();
        assert_eq!(rows, [(1, expected)]);
    }

    #[test]
    fn escapes_json_text() {
        let mut output = Vec::new();
        write_json_text("a\"\\\n\u{1}đ", &mut output);
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "\"a\\\"\\\\\\n\\u0001đ\""
        );
    }

    #[test]
    fn a_cancelled_query_is_told_once() {
        let queries = RunningQueries::default();
        let (running, mut cancelled) = queries.start("one");
        queries.cancel("other");
        assert!(cancelled.try_recv().is_err());
        queries.cancel("one");
        assert_eq!(cancelled.try_recv(), Ok(()));
        drop(running);
        assert!(queries.lock().is_empty());
    }
}
