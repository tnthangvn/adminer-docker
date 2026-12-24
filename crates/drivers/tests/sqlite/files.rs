use async_trait::async_trait;
use bytes::Bytes;
use ig_core::{AppError, ByteSink, CellPath, ErrorCode, FilterOp, RowKey};

use super::{Fixture, anywhere, at, filter, key};

#[derive(Default)]
struct File(Vec<u8>);

#[async_trait]
impl ByteSink for File {
    async fn start_file(&mut self, _: &str) -> Result<(), AppError> {
        Ok(())
    }

    async fn write(&mut self, bytes: Bytes) -> Result<(), AppError> {
        self.0.extend_from_slice(&bytes);
        Ok(())
    }
}

fn cell<'a>(table: &'a str, key: &'a RowKey, column: &'a str) -> CellPath<'a> {
    let table = at(table);
    CellPath { table, key, column }
}

#[tokio::test]
async fn reads_and_replaces_the_file_of_a_cell() {
    let fixture = Fixture::new(
        "CREATE TABLE \"ảnh/1\" (id INTEGER PRIMARY KEY, raw BLOB, note TEXT);
        INSERT INTO \"ảnh/1\" VALUES (1, x'00ff27', 'x'), (2, NULL, NULL), (3, 'chữ', ''), (4, 12, '');
        CREATE TABLE loose (raw BLOB); INSERT INTO loose VALUES (x'01');",
    )
    .await;
    let driver = &fixture.driver;
    let read = async |table: &str, key: &RowKey, column: &str| {
        let mut file = File::default();
        let read = driver.read_file(cell(table, key, column), &mut file).await;
        read.map(|()| file.0).map_err(|error| error.code)
    };
    let table = "ảnh/1";
    let ids = ["1", "2", "3", "4", "9"].map(|id| key(&[("id", id)]));

    assert_eq!(read(table, &ids[0], "raw").await, Ok(vec![0, 255, 39]));
    assert_eq!(read(table, &ids[2], "raw").await, Ok("chữ".into()));
    assert_eq!(read(table, &ids[3], "raw").await, Ok("12".into()));
    let rowid = key(&[("rowid", "1")]);
    assert_eq!(read("loose", &rowid, "raw").await, Ok(vec![1]));
    for (key, column, code) in [
        (&ids[1], "raw", ErrorCode::RowNotFound),
        (&ids[4], "raw", ErrorCode::RowNotFound),
        (&ids[0], "note", ErrorCode::RequestInvalid),
    ] {
        assert_eq!(read(table, key, column).await, Err(code));
    }

    let empty = driver.file_version(cell(table, &ids[1], "raw")).await;
    let empty = empty.unwrap();
    assert_eq!((empty.bytes, empty.version.as_str()), (None, "null"));
    let big: Vec<u8> = (0..3_000_001_u32).map(|n| (n * 7 / 3) as u8).collect();
    let target = cell(table, &ids[1], "raw");
    let written = driver.write_file(target, "null", big.clone().into()).await;
    assert_eq!(written.unwrap().affected, 1);
    assert!(read(table, &ids[1], "raw").await == Ok(big));

    let target = cell(table, &ids[0], "raw");
    let old = driver.file_version(target).await.unwrap();
    assert_eq!(old.bytes, Some(3));
    fixture.run("UPDATE \"ảnh/1\" SET raw = x'02' WHERE id = 1");
    let refused = driver.write_file(target, &old.version, Bytes::from_static(b"mine"));
    assert_eq!(refused.await.unwrap_err().code, ErrorCode::RowChanged);
    assert_eq!(read(table, &ids[0], "raw").await, Ok(vec![2]));

    let row = driver.get_row_start(at(table), &ids[1], 6).await.unwrap();
    let raw = row.cells[1].as_ref().unwrap();
    assert_eq!((raw.text.as_str(), raw.truncated), ("x'0002", true));
}

#[tokio::test]
async fn leaves_null_out_of_negative_filters() {
    let fixture = Fixture::new(
        "CREATE TABLE f (id INTEGER PRIMARY KEY, words TEXT, n INT);
        INSERT INTO f VALUES (1, 'Đường 50%', 10), (2, 'a_b', 9), (3, NULL, NULL), (4, 'a\\b', 8);",
    )
    .await;
    let cases = [
        (filter("words", FilterOp::NotContains, "ĐƯỜNG"), "2 4"),
        (filter("words", FilterOp::NotContains, "%"), "2 4"),
        (filter("words", FilterOp::NotContains, "_"), "1 4"),
        (filter("words", FilterOp::NotContains, "\\"), "1 2"),
        (filter("words", FilterOp::NotIn, "a_b,\"Đường 50%\""), "4"),
        (filter("words", FilterOp::NotIn, "none"), "1 2 4"),
        (filter("n", FilterOp::NotIn, "9"), "1 4"),
        (filter("n", FilterOp::NotIn, "9, 10"), "4"),
        (anywhere(FilterOp::NotContains, "a"), "1"),
        (anywhere(FilterOp::NotIn, "10,a_b"), "4"),
    ];
    for (filter, expected) in cases {
        let found = fixture.first_column("f", vec![filter.clone()]).await;
        assert_eq!(found.join(" "), expected, "{filter:?}");
    }

    let search = ig_core::RowSearch {
        filters: vec![
            filter("words", FilterOp::NotContains, "_"),
            filter("n", FilterOp::NotIn, "10"),
        ],
        ..super::all()
    };
    let page = fixture.search("f", search).await.unwrap();
    assert!(page.sql.contains("NOT \"words\" LIKE"), "{}", page.sql);
    let written = page.sql.replace('*', "words");
    assert_eq!(fixture.texts(&written), ["a\\b"]);

    for op in [FilterOp::Matches, FilterOp::NotMatches] {
        let filters = [filter("words", op, "a")];
        let refused = fixture.driver.count_rows(at("f"), &filters).await;
        assert_eq!(refused.unwrap_err().code, ErrorCode::Unsupported);
    }
}
