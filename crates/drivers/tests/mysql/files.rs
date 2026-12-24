use async_trait::async_trait;
use bytes::Bytes;
use ig_core::{AppError, ByteSink, Cell, CellPath, ErrorCode, FileVersion, RowKey};

use crate::support::{Fixture, message};

const SETUP: &str = "
CREATE TABLE `ảnh/1` (id int PRIMARY KEY, `nội dung` longblob, small varbinary(99), note text);
INSERT INTO `ảnh/1` VALUES (1, x'00ff27', x'01', 'x'), (2, NULL, NULL, NULL), (3, '', '', '');
CREATE VIEW seen AS SELECT * FROM `ảnh/1`";
const TABLE: &str = "ảnh/1";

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

impl Fixture {
    fn cell<'a>(&'a self, table: &'a str, key: &'a RowKey, column: &'a str) -> CellPath<'a> {
        CellPath {
            table: self.table(table),
            key,
            column,
        }
    }

    async fn read(&self, cell: CellPath<'_>) -> Result<File, AppError> {
        let mut file = File::default();
        self.driver.read_file(cell, &mut file).await?;
        assert_eq!(file.starts, 1);
        Ok(file)
    }

    async fn version(&self, cell: CellPath<'_>) -> FileVersion {
        self.driver.file_version(cell).await.unwrap()
    }
}

#[tokio::test]
async fn reads_and_replaces_the_file_of_a_cell() {
    let Some(mut fixture) = Fixture::new("ig_files", SETUP).await else {
        return;
    };
    let (first, second, third) = (key("1"), key("2"), key("3"));
    let big: Vec<u8> = (0..9_000_001_u32).map(|n| (n * 7 / 3) as u8).collect();
    {
        let content = |key| fixture.cell(TABLE, key, "nội dung");
        let file = fixture.read(content(&first)).await.unwrap();
        assert_eq!(file.content, [0, 255, 39]);
        let file = fixture.read(content(&third)).await.unwrap();
        assert!(file.content.is_empty());
        assert_eq!(fixture.version(content(&third)).await.bytes, Some(0));
        let empty = fixture.version(content(&second)).await;
        assert_eq!((empty.bytes, empty.version.as_str()), (None, "null"));
        let failed = fixture.read(content(&second)).await.err().unwrap();
        assert_eq!(failed.code, ErrorCode::RowNotFound);

        let written = fixture
            .driver
            .write_file(content(&second), "null", big.clone().into());
        assert_eq!(written.await.unwrap().affected, 1);
        let file = fixture.read(content(&second)).await.unwrap();
        assert!(file.content == big);
        assert!(file.largest <= 4 * 1024 * 1024, "{}", file.largest);
        let saved = fixture.version(content(&second)).await;
        assert_eq!(saved.bytes, Some(9_000_001));
        let again = fixture
            .driver
            .write_file(content(&second), &saved.version, big.into());
        assert_eq!(again.await.unwrap().affected, 1);
    }

    let old = fixture.version(fixture.cell(TABLE, &first, "nội dung"));
    let old = old.await.version;
    fixture
        .run("UPDATE `ảnh/1` SET `nội dung` = x'02' WHERE id = 1")
        .await;
    let content = fixture.cell(TABLE, &first, "nội dung");
    let mine = Bytes::from_static(b"mine");
    let failed = fixture.driver.write_file(content, &old, mine).await;
    assert_eq!(failed.unwrap_err().code, ErrorCode::RowChanged);
    assert_eq!(fixture.read(content).await.unwrap().content, [2]);

    let small = fixture.cell(TABLE, &first, "small");
    let old = fixture.version(small).await.version;
    let write = |size| fixture.driver.write_file(small, &old, vec![1; size].into());
    message(write(100).await.unwrap_err());
    write(99).await.unwrap();

    let missing = key("9");
    let without_key = RowKey::default();
    for (cell, expected) in [
        (
            fixture.cell(TABLE, &missing, "small"),
            ErrorCode::RowNotFound,
        ),
        (
            fixture.cell(TABLE, &third, "note"),
            ErrorCode::RequestInvalid,
        ),
        (
            fixture.cell(TABLE, &third, "nothing"),
            ErrorCode::QueryFailed,
        ),
        (
            fixture.cell(TABLE, &without_key, "small"),
            ErrorCode::RequestInvalid,
        ),
        (fixture.cell("seen", &first, "small"), ErrorCode::RowNoKey),
    ] {
        let failed = fixture.driver.file_version(cell).await.unwrap_err();
        assert_eq!(failed.code, expected);
        assert_eq!(fixture.read(cell).await.err().unwrap().code, expected);
        let failed = fixture.driver.write_file(cell, "null", Bytes::new()).await;
        assert_eq!(failed.unwrap_err().code, expected);
    }
    fixture.drop().await;
}

#[tokio::test]
async fn never_cuts_what_the_server_cannot_carry() {
    let Some(mut fixture) = Fixture::new("ig_file_limits", SETUP).await else {
        return;
    };
    let packet: usize = fixture
        .single("@@global.max_allowed_packet")
        .await
        .parse()
        .unwrap();
    let limit = packet - 1024;
    let second = key("2");
    let content = fixture.cell(TABLE, &second, "nội dung");
    let write = |size: usize| {
        fixture
            .driver
            .write_file(content, "null", vec![7; size].into())
    };

    let refused = message(write(limit + 1).await.unwrap_err());
    let expected = format!(
        "The file has {} bytes, more than max_allowed_packet of the server allows ({limit}).",
        limit + 1
    );
    assert_eq!(refused, expected);
    assert_eq!(fixture.version(content).await.bytes, None);

    let size = limit / 2 + 1;
    write(size).await.unwrap();
    assert_eq!(fixture.version(content).await.bytes, Some(size as u64));
    assert_eq!(fixture.read(content).await.unwrap().content.len(), size);
    let table = fixture.table(TABLE);
    let whole = fixture.driver.get_row(table, &second).await.unwrap_err();
    assert!(message(whole).contains(&limit.to_string()));

    let start = fixture.driver.get_row_start(table, &second, 6).await;
    let cells = start.unwrap().cells;
    let text = |text: &str, truncated| {
        Some(Cell {
            text: text.to_owned(),
            truncated,
        })
    };
    assert_eq!(cells, [text("2", false), text("0x0707", true), None, None]);
    let first = fixture.driver.get_row_start(table, &key("1"), 8).await;
    let expected = [
        text("1", false),
        text("0x00FF27", false),
        text("0x01", false),
        text("x", false),
    ];
    assert_eq!(first.unwrap().cells, expected);
    fixture.drop().await;
}
