mod support;

use async_trait::async_trait;
use bytes::Bytes;
use ig_core::{AppError, ByteSink, CellPath, ErrorCode, FileVersion, RowKey, SqlDriver, TablePath};
use support::Server;

const SETUP: &str = r#"
CREATE DOMAIN photo AS bytea CHECK (octet_length(VALUE) < 100);
CREATE TABLE "ảnh/1" (id int PRIMARY KEY, "nội dung" bytea, small photo, note text);
INSERT INTO "ảnh/1" VALUES (1, '\x00ff27', '\x01', 'x'), (2, NULL, NULL, NULL), (3, '\x', '\x', '');
CREATE VIEW seen AS SELECT * FROM "ảnh/1""#;

#[derive(Default)]
struct File {
    starts: usize,
    largest: usize,
    content: Vec<u8>,
}

#[async_trait]
impl ByteSink for File {
    async fn start_file(&mut self, _: &str) -> Result<(), AppError> {
        self.starts += 1;
        Ok(())
    }

    async fn write(&mut self, bytes: Bytes) -> Result<(), AppError> {
        self.largest = self.largest.max(bytes.len());
        self.content.extend_from_slice(&bytes);
        Ok(())
    }
}

fn key(id: &str) -> RowKey {
    RowKey([("id".to_owned(), Some(id.to_owned()))].into())
}

fn cell<'a>(table: &'a str, key: &'a RowKey, column: &'a str) -> CellPath<'a> {
    let table = TablePath {
        database: "ig_test_files",
        schema: "public",
        table,
    };
    CellPath { table, key, column }
}

async fn read(driver: &dyn SqlDriver, cell: CellPath<'_>) -> Result<File, AppError> {
    let mut file = File::default();
    driver.read_file(cell, &mut file).await?;
    assert_eq!(file.starts, 1);
    Ok(file)
}

async fn version(driver: &dyn SqlDriver, cell: CellPath<'_>) -> FileVersion {
    driver.file_version(cell).await.unwrap()
}

#[tokio::test]
async fn reads_and_replaces_the_file_of_a_cell() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let client = server.create_database("ig_test_files").await;
    client.batch_execute(SETUP).await.unwrap();
    let driver = server.driver("ig_test_files").await;
    let driver = driver.as_ref();
    let (first, second, third) = (key("1"), key("2"), key("3"));
    let table = "ảnh/1";
    let content = |key| cell(table, key, "nội dung");

    let file = read(driver, content(&first)).await.unwrap();
    assert_eq!(file.content, [0, 255, 39]);
    assert!(
        read(driver, content(&third))
            .await
            .unwrap()
            .content
            .is_empty()
    );
    assert_eq!(version(driver, content(&third)).await.bytes, Some(0));
    let empty = version(driver, content(&second)).await;
    assert_eq!((empty.bytes, empty.version.as_str()), (None, "null"));

    let big: Vec<u8> = (0..9_000_001_u32).map(|n| (n * 7 / 3) as u8).collect();
    let written = driver.write_file(content(&second), "null", big.clone().into());
    assert_eq!(written.await.unwrap().affected, 1);
    let file = read(driver, content(&second)).await.unwrap();
    assert!(file.content == big);
    assert!(file.largest <= 4 * 1024 * 1024, "{}", file.largest);
    assert_eq!(
        version(driver, content(&second)).await.bytes,
        Some(9_000_001)
    );

    let old = version(driver, content(&first)).await.version;
    client
        .batch_execute(r#"UPDATE "ảnh/1" SET "nội dung" = '\x02' WHERE id = 1"#)
        .await
        .unwrap();
    let refused = driver.write_file(content(&first), &old, Bytes::from_static(b"mine"));
    assert_eq!(refused.await.unwrap_err().code, ErrorCode::RowChanged);
    assert_eq!(read(driver, content(&first)).await.unwrap().content, [2]);

    let small = cell(table, &first, "small");
    let old = version(driver, small).await.version;
    let too_long = driver.write_file(small, &old, vec![1; 100].into()).await;
    assert_eq!(too_long.unwrap_err().code, ErrorCode::QueryFailed);
    driver
        .write_file(small, &old, vec![1; 99].into())
        .await
        .unwrap();

    let missing = key("9");
    let without_key = RowKey::default();
    for (cell, expected) in [
        (content(&missing), ErrorCode::RowNotFound),
        (cell(table, &third, "note"), ErrorCode::RequestInvalid),
        (cell(table, &third, "nothing"), ErrorCode::QueryFailed),
        (content(&without_key), ErrorCode::RequestInvalid),
        (cell("seen", &first, "small"), ErrorCode::RowNoKey),
    ] {
        let failed = driver.file_version(cell).await.unwrap_err();
        assert_eq!(failed.code, expected);
        assert_eq!(read(driver, cell).await.err().unwrap().code, expected);
        let failed = driver.write_file(cell, "null", Bytes::new()).await;
        assert_eq!(failed.unwrap_err().code, expected);
    }
    client
        .batch_execute(r#"UPDATE "ảnh/1" SET "nội dung" = NULL WHERE id = 3"#)
        .await
        .unwrap();
    let failed = read(driver, content(&third)).await.err().unwrap();
    assert_eq!(failed.code, ErrorCode::RowNotFound);
    server.drop_database("ig_test_files").await;
}

#[tokio::test]
async fn cuts_only_long_binary_values_of_a_row() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "ig_test_row_start";
    let client = server.create_database(database).await;
    let setup = r"CREATE TABLE t (id int PRIMARY KEY, raw bytea, note text);
        INSERT INTO t VALUES (1, '\x01020304', repeat('a', 50))";
    client.batch_execute(setup).await.unwrap();
    let driver = server.driver(database).await;
    let table = TablePath {
        database,
        schema: "public",
        table: "t",
    };

    for (limit, text, truncated) in [(6, r"\x0102", true), (10, r"\x01020304", false)] {
        let row = driver.get_row_start(table, &key("1"), limit).await.unwrap();
        let raw = row.cells[1].as_ref().unwrap();
        assert_eq!((raw.text.as_str(), raw.truncated), (text, truncated));
        assert_eq!(row.cells[2].as_ref().unwrap().text.len(), 50);
    }
    server.drop_database(database).await;
}
