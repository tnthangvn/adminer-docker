use std::{collections::BTreeMap, time::Duration};

use async_trait::async_trait;
use bytes::Bytes;
use ig_core::{
    AppError, ByteSink, ByteSource, ErrorCode, ExportFormat, ExportRequest, ExportScope,
    ExportedTable, FilterOp, ImportProgress, RowFormat, RowImport, RowImportMode, SqlImport,
    SqlImportReport,
};
use rusqlite::Connection;

use super::{Fixture, SHOP, at, filter};

const HARD: &str = "\
PRAGMA user_version = 7;
CREATE TABLE child (id INT REFERENCES parent, made AS (id * 2) STORED);
CREATE TABLE parent (id INTEGER PRIMARY KEY);
CREATE TABLE \"đơn \"\"1\"\"\" (a, b TEXT, c REAL, d NUMERIC, e BLOB, f BOOLEAN);
CREATE TABLE pair (a INT, b ANY, PRIMARY KEY (a, b)) STRICT, WITHOUT ROWID;
CREATE TABLE counted (id INTEGER PRIMARY KEY AUTOINCREMENT);
CREATE TABLE emptied (id INTEGER PRIMARY KEY AUTOINCREMENT);
CREATE VIRTUAL TABLE note USING fts5(title, body);
CREATE VIRTUAL TABLE bare USING fts5(body, content = '');
CREATE VIRTUAL TABLE place USING rtree(id, x1, x2);
CREATE VIEW late AS SELECT * FROM early;
CREATE VIEW early AS SELECT id FROM parent -- the end";

const HARD_REST: &str = "\
CREATE INDEX child_half ON child (id / 2) WHERE id > 1;
CREATE TRIGGER parent_added AFTER INSERT ON PARENT BEGIN INSERT INTO child VALUES (99); END;
CREATE TRIGGER late_added INSTEAD OF INSERT ON late BEGIN SELECT 1; END;
INSERT INTO child VALUES (1), (2), (404);
INSERT INTO counted VALUES (5), (50); DELETE FROM counted WHERE id = 50;
INSERT INTO emptied VALUES (3); DELETE FROM emptied;
INSERT INTO pair VALUES (1, 'it''s'), (1, 1), (1, x'00'), (2, 1.0);
INSERT INTO \"đơn \"\"1\"\"\" (rowid, a, b, c, d, e, f) VALUES
    (10, 1, '1', 1, '1.50', x'', 1), (20, '1', NULL, 9e999, -9e999, 'text', 'yes'),
    (30, 9223372036854775807, 'a' || char(10) || 'b;--', 0.1, 1e300, x'00ff', NULL),
    (40, -9223372036854775808, 'a' || char(0) || 'b', -0.0, 'x', 5, 0),
    (50, CAST(x'ff61' AS TEXT), '', 1e-300, 123456789012345678, 1.5, 2);
INSERT INTO note (rowid, title, body) VALUES (4, 'one', 'some words'), (8, 'two', 'more words');
INSERT INTO bare (rowid, body) VALUES (1, 'gone');
INSERT INTO place VALUES (1, 0.1, 0.2), (2, 5, 6);";

struct Chunks(Vec<Result<Bytes, AppError>>);

impl Chunks {
    fn new(content: &[u8], size: usize) -> Self {
        let chunks = content.chunks(size).rev();
        Self(
            chunks
                .map(|chunk| Ok(Bytes::copy_from_slice(chunk)))
                .collect(),
        )
    }
}

#[async_trait]
impl ByteSource for Chunks {
    async fn next(&mut self) -> Result<Option<Bytes>, AppError> {
        self.0.pop().transpose()
    }
}

struct Endless(Bytes);

#[async_trait]
impl ByteSource for Endless {
    async fn next(&mut self) -> Result<Option<Bytes>, AppError> {
        tokio::time::sleep(Duration::from_millis(5)).await;
        Ok(Some(self.0.clone()))
    }
}

#[derive(Default)]
struct Files {
    files: Vec<(String, Vec<u8>)>,
    largest: usize,
    fails_after: Option<usize>,
}

#[async_trait]
impl ByteSink for Files {
    async fn start_file(&mut self, table: &str) -> Result<(), AppError> {
        self.files.push((table.to_owned(), Vec::new()));
        Ok(())
    }

    async fn write(&mut self, bytes: Bytes) -> Result<(), AppError> {
        if self.files.is_empty() {
            self.files.push((String::new(), Vec::new()));
        }
        self.largest = self.largest.max(bytes.len());
        let content = &mut self.files.last_mut().unwrap().1;
        content.extend_from_slice(&bytes);
        match self.fails_after {
            Some(limit) if content.len() > limit => Err(ErrorCode::Unexpected.into()),
            _ => Ok(()),
        }
    }
}

fn exported(tables: &[&str], format: ExportFormat) -> ExportRequest {
    let tables = tables.iter().map(|&name| ExportedTable {
        name: name.to_owned(),
        structure: true,
        data: true,
    });
    ExportRequest {
        scope: ExportScope {
            schema: "-".to_owned(),
            whole_database: false,
            everything: false,
            tables: tables.collect(),
        },
        format,
        gzip: false,
        drop_existing: false,
        filters: Vec::new(),
    }
}

fn everything(format: ExportFormat) -> ExportRequest {
    let mut request = exported(&[], format);
    request.scope.everything = true;
    request
}

async fn export(fixture: &Fixture, request: &ExportRequest) -> Vec<(String, String)> {
    let mut files = Files::default();
    fixture
        .driver
        .export("main", request, &mut files)
        .await
        .unwrap();
    let files = files.files.into_iter();
    files
        .map(|(name, content)| (name, String::from_utf8(content).unwrap()))
        .collect()
}

async fn script(fixture: &Fixture, request: &ExportRequest) -> String {
    export(fixture, request).await.remove(0).1
}

async fn import(
    fixture: &Fixture,
    content: &str,
    stop_on_error: bool,
    transaction: bool,
) -> SqlImportReport {
    let options = SqlImport {
        schema: "-".to_owned(),
        stop_on_error,
        transaction,
        replace: false,
    };
    let mut source = Chunks::new(content.as_bytes(), 777);
    let report = fixture
        .driver
        .import_sql("main", &options, &mut source)
        .await;
    report.unwrap()
}

async fn import_rows(
    fixture: &Fixture,
    table: &str,
    content: &[u8],
    header: bool,
    mode: RowImportMode,
) -> Result<u64, AppError> {
    let options = RowImport {
        format: RowFormat::Csv,
        header,
        mode,
    };
    let mut source = Chunks::new(content, 5);
    let imported = fixture
        .driver
        .import_rows(at(table), &options, &mut source)
        .await;
    imported.map(|imported| imported.rows)
}

fn contents(connection: &Connection) -> BTreeMap<String, Vec<String>> {
    let read = |statement: &str| -> Vec<String> {
        let mut statement = connection.prepare(statement).unwrap();
        let count = statement.column_count();
        let rows = statement.query_map([], |row| {
            let cells: rusqlite::Result<Vec<_>> = (0..count)
                .map(|index| Ok(format!("{:?}", row.get_ref(index)?)))
                .collect();
            Ok(cells?.join("|"))
        });
        rows.unwrap().map(Result::unwrap).collect()
    };
    let names = "SELECT name FROM pragma_table_list
        WHERE schema = 'main' AND type IN ('table', 'virtual') AND name <> 'sqlite_schema'";
    let mut statement = connection.prepare(names).unwrap();
    let names = statement
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap();
    let mut contents: BTreeMap<_, _> = names
        .map(|name| {
            let name = name.unwrap();
            let path = name.replace('"', "\"\"");
            let rowids = connection.prepare(&format!("SELECT rowid FROM \"{path}\""));
            let rowid = if rowids.is_ok() { "rowid, " } else { "" };
            (name, read(&format!("SELECT {rowid}* FROM \"{path}\"")))
        })
        .collect();
    contents.insert(
        "schema".to_owned(),
        read("SELECT type, name, tbl_name, sql FROM sqlite_schema ORDER BY type, name"),
    );
    contents.insert("version".to_owned(), read("PRAGMA user_version"));
    contents.insert("check".to_owned(), read("PRAGMA integrity_check"));
    contents
}

async fn hard() -> Fixture {
    let fixture = Fixture::new(HARD).await;
    fixture.run(&format!("PRAGMA foreign_keys = OFF; {HARD_REST}"));
    fixture
}

#[tokio::test]
async fn everything_comes_back_the_same() {
    let source = hard().await;
    let mut request = everything(ExportFormat::Sql);
    let content = script(&source, &request).await;
    assert!(content.starts_with("-- Not exported: page size"));
    let left_out = "-- Not exported: rows of the virtual table \"bare\"\n";
    assert!(content.contains(left_out), "{content}");
    let mut expected = contents(&source.connection());
    assert_eq!(expected["check"], ["Text([111, 107])"]);
    expected.remove("bare");

    let with_sqlite = Fixture::new("").await;
    with_sqlite.run(&content);
    let mut found = contents(&with_sqlite.connection());
    found.remove("bare");
    assert_eq!(found, expected);

    let target = Fixture::new("").await;
    for (transaction, drop_existing) in [(true, false), (false, true), (true, true)] {
        request.drop_existing = drop_existing;
        let content = script(&source, &request).await;
        let report = import(&target, &content, true, transaction).await;
        assert_eq!((report.failed, &report.errors[..]), (0, &[][..]));
        let mut found = contents(&target.connection());
        found.remove("bare");
        assert_eq!(found, expected, "{transaction} {drop_existing}");
    }
    let matches = "SELECT quote(rowid) FROM note WHERE note MATCH 'more'";
    assert_eq!(target.texts(matches), ["8"]);
}

#[tokio::test]
async fn keeps_a_table_whose_rows_it_cannot_export() {
    let setup = "CREATE VIRTUAL TABLE \"b\"\"are\" USING fts5(body, content = '');
        INSERT INTO \"b\"\"are\" (rowid, body) VALUES (3, 'kept');
        CREATE TABLE plain (id INTEGER PRIMARY KEY); INSERT INTO plain VALUES (1)";
    let source = Fixture::new(setup).await;
    let mut request = everything(ExportFormat::Sql);
    request.drop_existing = true;
    let content = script(&source, &request).await;
    let left_out = "-- Not exported: rows of the virtual table \"b\"\"are\". \
        An existing table with this name is kept as it is\n";
    assert!(content.contains(left_out), "{content}");

    let empty = Fixture::new("").await;
    for target in [&source, &empty] {
        let report = import(target, &content, true, true).await;
        assert_eq!((report.failed, &report.errors[..]), (0, &[][..]));
    }
    let matches = "SELECT quote(rowid) FROM \"b\"\"are\" WHERE \"b\"\"are\" MATCH 'kept'";
    assert_eq!(source.texts(matches), ["3"]);
    assert_eq!(empty.texts(matches), Vec::<String>::new());

    request.scope.everything = false;
    request.scope.tables = exported(&["b\"are"], ExportFormat::Sql).scope.tables;
    request.scope.tables[0].data = false;
    let content = script(&source, &request).await;
    assert!(!content.contains("DROP"), "{content}");
}

#[tokio::test]
async fn exports_only_the_chosen_parts() {
    let source = Fixture::new(SHOP).await;
    let mut request = exported(&["order", "shop"], ExportFormat::Sql);
    request.scope.tables[1].structure = false;
    let content = script(&source, &request).await;
    assert!(content.contains("CREATE TABLE \"order\""));
    assert!(content.contains("CREATE INDEX order_big"));
    assert!(content.contains("CREATE TRIGGER order_added"));
    assert!(!content.contains("CREATE TABLE shop") && !content.contains("CREATE VIEW"));
    assert!(content.contains("INSERT INTO \"shop\" (\"id\", \"code\") VALUES\n(1, 'a');"));
    assert!(content.contains("VALUES ('shop', 7);"), "{content}");
    let rows = "INSERT INTO \"order\" (\"id\", \"shop_id\", \"total\", \"note\") VALUES
(5, 1, 10, 'x'),\n(9, 1, 200.5, NULL);";
    assert!(content.contains(rows), "{content}");

    let mut request = exported(&["order"], ExportFormat::Sql);
    request.scope.tables[0].structure = false;
    request.filters = vec![filter("total", FilterOp::Gt, "100")];
    let content = script(&source, &request).await;
    assert!(content.contains("(9, 1, 200.5, NULL)") && !content.contains("(5, 1"));
    assert!(content.starts_with("-- Only the filtered rows\n"));

    let mut files = Files::default();
    let missing = exported(&["none"], ExportFormat::Csv);
    let error = source
        .driver
        .export("main", &missing, &mut files)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::TableNotFound);
    let mut two = exported(&["order", "shop"], ExportFormat::Csv);
    two.filters = vec![filter("id", FilterOp::Eq, "1")];
    let error = source
        .driver
        .export("main", &two, &mut files)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::RequestInvalid);
    assert!(files.files.is_empty());
}

#[tokio::test]
async fn writes_text_formats() {
    let fixture = Fixture::new(
        "CREATE TABLE t (id INTEGER PRIMARY KEY, \"a,b\" TEXT, done BOOLEAN, raw BLOB, n REAL);
        INSERT INTO t VALUES (1, 'say \"hi\"', 1, x'0a', 1), (2, '', 0, NULL, 9e999), (3, NULL, 2, 'x', 0.1);
        CREATE TABLE none (a); CREATE VIEW v AS SELECT id FROM t WHERE id = 3;",
    )
    .await;
    let csv =
        "id,\"a,b\",done,raw,n\n1,\"say \"\"hi\"\"\",1,x'0a',1.0\n2,\"\",0,,inf\n3,,2,x,0.1\n";
    let file = |name: &str, text: &str| (name.to_owned(), text.to_owned());
    let files = export(&fixture, &everything(ExportFormat::Csv)).await;
    assert_eq!(files, [file("none", "a\n"), file("t", csv)]);

    let tsv = "id\ta,b\tdone\traw\tn\n1\t\"say \"\"hi\"\"\"\t1\tx'0a'\t1.0\n2\t\"\"\t0\t\tinf\n3\t\t2\tx\t0.1\n";
    let files = export(&fixture, &exported(&["t"], ExportFormat::Tsv)).await;
    assert_eq!(files, [file("t", tsv)]);

    let files = export(&fixture, &exported(&["t", "none", "v"], ExportFormat::Json)).await;
    let rows: serde_json::Value = serde_json::from_str(&files[0].1).unwrap();
    assert_eq!(
        rows,
        serde_json::json!([
            { "id": 1, "a,b": "say \"hi\"", "done": 1, "raw": "x'0a'", "n": 1.0 },
            { "id": 2, "a,b": "", "done": 0, "raw": null, "n": "inf" },
            { "id": 3, "a,b": null, "done": 2, "raw": "x", "n": 0.1 },
        ])
    );
    assert_eq!(
        files[1..],
        [file("none", "[]\n"), file("v", "[\n{\"id\":3}\n]\n")]
    );
}

#[tokio::test]
async fn streams_large_tables() {
    let fixture = Fixture::new(
        "CREATE TABLE big (id INTEGER PRIMARY KEY, words TEXT);
        WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < 100000)
        INSERT INTO big SELECT n, printf('%.50c', 'x') FROM c;",
    )
    .await;
    let mut files = Files::default();
    let request = exported(&["big"], ExportFormat::Sql);
    fixture
        .driver
        .export("main", &request, &mut files)
        .await
        .unwrap();
    assert!(files.largest < 100_000, "{}", files.largest);
    let content = String::from_utf8(files.files.remove(0).1).unwrap();
    assert!(content.matches("INSERT INTO").count() > 10);

    let target = Fixture::new("").await;
    let report = import(&target, &content, true, true).await;
    assert_eq!(report.failed, 0);
    let count = "SELECT quote(count(*)) || quote(sum(id)) FROM big";
    assert_eq!(target.texts(count), fixture.texts(count));

    let mut broken = Files {
        fails_after: Some(200_000),
        ..Files::default()
    };
    let error = fixture
        .driver
        .export("main", &request, &mut broken)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Unexpected);
    fixture.run("DELETE FROM big WHERE id = 1");
}

#[tokio::test]
async fn reports_failing_statements() {
    let content = "\u{feff}CREATE TABLE t (a UNIQUE);\nINSERT INTO t VALUES (1);\n\n
INSERT INTO t VALUES (1);\nATTACH 'x.db' AS x;\nINSERT INTO t VALUES (2)";
    let fixture = Fixture::new("").await;
    let report = import(&fixture, content, false, false).await;
    assert_eq!((report.statements, report.failed), (5, 2));
    let errors: Vec<_> = report
        .errors
        .iter()
        .map(|e| (e.statement, e.line))
        .collect();
    assert_eq!(errors, [(3, 5), (4, 6)]);
    assert_eq!(report.errors[0].message, "UNIQUE constraint failed: t.a");
    assert_eq!(fixture.texts("SELECT quote(a) FROM t"), ["1", "2"]);

    let fixture = Fixture::new("").await;
    let report = import(&fixture, content, true, false).await;
    assert_eq!((report.statements, report.failed), (3, 1));
    assert_eq!(fixture.texts("SELECT quote(a) FROM t"), ["1"]);

    let fixture = Fixture::new("").await;
    let report = import(&fixture, content, false, true).await;
    assert_eq!((report.statements, report.failed), (3, 1));
    assert_eq!(fixture.texts("SELECT name FROM sqlite_schema"), [""; 0]);

    let fixture = Fixture::new("CREATE TABLE t (a)").await;
    let report = import(&fixture, "BEGIN; INSERT INTO t VALUES (1);", true, false).await;
    assert_eq!(report.failed, 1);
    assert!(
        report.errors[0]
            .message
            .contains("ends inside a transaction")
    );
    assert_eq!(fixture.texts("SELECT quote(a) FROM t"), [""; 0]);
}

#[tokio::test]
async fn an_undone_part_of_a_file_is_an_error() {
    for (script, transaction, failed, stored) in [
        (
            "BEGIN; INSERT INTO t VALUES (1); ROLLBACK; INSERT INTO t VALUES (2);",
            false,
            1,
            vec!["2"],
        ),
        (
            "INSERT INTO t VALUES (1); ROLLBACK; INSERT INTO t VALUES (2);",
            true,
            1,
            vec![],
        ),
        (
            "INSERT INTO t VALUES (1); SAVEPOINT a; INSERT INTO t VALUES (2);
            ROLLBACK TRANSACTION TO SAVEPOINT a; RELEASE a; INSERT INTO t VALUES (3);",
            true,
            0,
            vec!["1", "3"],
        ),
        (
            "BEGIN; INSERT INTO t VALUES (1); END; INSERT INTO t VALUES (2);",
            false,
            0,
            vec!["1", "2"],
        ),
    ] {
        let fixture = Fixture::new("CREATE TABLE t (a)").await;
        let report = import(&fixture, script, false, transaction).await;
        assert_eq!(report.failed, failed, "{script}");
        if failed > 0 {
            let message = &report.errors[0].message;
            assert!(message.contains("changes were undone"), "{message}");
        }
        assert_eq!(fixture.texts("SELECT quote(a) FROM t"), stored, "{script}");
    }
}

#[tokio::test]
async fn tells_how_far_an_unreadable_file_came() {
    let options = |transaction| SqlImport {
        schema: "-".to_owned(),
        stop_on_error: false,
        transaction,
        replace: false,
    };
    for (script, transaction, statements, saved) in [
        ("INSERT INTO t VALUES (1); INSERT INTO t ", false, 1, 1),
        ("INSERT INTO t VALUES (1); INSERT INTO t ", true, 1, 0),
        ("SELECT 1; SELECT x; SELECT 2;", false, 3, 2),
        ("SELECT 1; BEGIN; SELECT 2;", false, 3, 1),
        ("BEGIN; SELECT 1; COMMIT; BEGIN; SELECT 2;", false, 5, 3),
        (
            "SELECT 1; BEGIN; SELECT 1; ROLLBACK; SELECT 2;",
            false,
            5,
            2,
        ),
        ("SELECT 1; SELECT '\0'; SELECT 2;", false, 1, 1),
    ] {
        let fixture = Fixture::new("CREATE TABLE t (a)").await;
        let mut source = Chunks::new(script.as_bytes(), 7);
        source.0.insert(0, Err(ErrorCode::ImportUnreadable.into()));
        let options = options(transaction);
        let work = fixture.driver.import_sql("main", &options, &mut source);
        let error = work.await.unwrap_err();
        assert_eq!(error.code, ErrorCode::ImportUnreadable, "{script}");
        let expected = ImportProgress { statements, saved };
        assert_eq!(error.progress.as_deref(), Some(&expected), "{script}");
    }
}

#[tokio::test]
async fn a_postgresql_dump_needs_postgresql() {
    let fixture = Fixture::new("CREATE TABLE t (a)").await;
    let start = b"PGDMP\x01\x0e\x00\x04\x08\x01";
    let options = SqlImport {
        schema: "-".to_owned(),
        stop_on_error: true,
        transaction: false,
        replace: false,
    };
    let mut source = Chunks::new(start, 3);
    let work = fixture.driver.import_sql("main", &options, &mut source);
    assert_eq!(
        work.await.unwrap_err().code,
        ErrorCode::ArchiveNeedsPostgres
    );
    let contents = fixture
        .driver
        .read_archive(&mut Chunks::new(start, 3))
        .await;
    assert_eq!(contents.unwrap_err().code, ErrorCode::ArchiveNeedsPostgres);
    let mut script = Chunks::new(b"SELECT", 3);
    let contents = fixture.driver.read_archive(&mut script).await;
    assert_eq!(contents.unwrap(), None);
}

#[tokio::test]
async fn text_that_is_not_utf8_stops_a_plain_export() {
    let fixture = Fixture::new(
        "CREATE TABLE \"tên\" (id INT, \"ghi chú\");
        INSERT INTO \"tên\" VALUES (1, 'đủ'), (2, CAST(x'61ff' AS TEXT));",
    )
    .await;
    for format in [ExportFormat::Csv, ExportFormat::Tsv, ExportFormat::Json] {
        let request = exported(&["tên"], format);
        let work = fixture
            .driver
            .export("main", &request, &mut Files::default())
            .await;
        let error = work.unwrap_err();
        assert_eq!(error.code, ErrorCode::QueryFailed);
        let message = error.message.unwrap();
        assert!(message.contains("\"tên\""), "{message}");
        assert!(message.contains("\"ghi chú\""), "{message}");
    }
}

#[tokio::test]
async fn a_damaged_or_abandoned_file_changes_nothing() {
    let fixture = Fixture::new("CREATE TABLE t (a)").await;
    let damaged = || {
        let mut source = Chunks::new(b"INSERT INTO t VALUES (1);", 100);
        source.0.insert(0, Err(ErrorCode::ImportUnreadable.into()));
        source
    };
    let options = SqlImport {
        schema: "-".to_owned(),
        stop_on_error: true,
        transaction: true,
        replace: false,
    };
    let imported = fixture
        .driver
        .import_sql("main", &options, &mut damaged())
        .await;
    assert_eq!(imported.unwrap_err().code, ErrorCode::ImportUnreadable);
    let rows = RowImport {
        format: RowFormat::Csv,
        header: false,
        mode: RowImportMode::Insert,
    };
    let imported = fixture
        .driver
        .import_rows(at("t"), &rows, &mut damaged())
        .await;
    assert_eq!(imported.unwrap_err().code, ErrorCode::ImportUnreadable);

    let limit = Duration::from_millis(300);
    let mut endless = Endless(Bytes::from_static(b"INSERT INTO t VALUES (2);\n"));
    let work = fixture.driver.import_sql("main", &options, &mut endless);
    assert!(tokio::time::timeout(limit, work).await.is_err());
    let mut endless = Endless(Bytes::from_static(b"3\n"));
    let work = fixture.driver.import_rows(at("t"), &rows, &mut endless);
    assert!(tokio::time::timeout(limit, work).await.is_err());

    fixture
        .connection()
        .busy_timeout(Duration::from_secs(5))
        .unwrap();
    tokio::time::sleep(limit).await;
    fixture.run("INSERT INTO t VALUES (4)");
    assert_eq!(fixture.texts("SELECT quote(a) FROM t"), ["4"]);
}

#[tokio::test]
async fn imports_rows() {
    let fixture = Fixture::new(
        "CREATE TABLE t (id INTEGER PRIMARY KEY, words TEXT DEFAULT 'usual', done BOOLEAN,
            raw BLOB, twice AS (id * 2));
        INSERT INTO t (id, words) VALUES (1, 'old');
        CREATE TABLE plain (a INT NOT NULL);",
    )
    .await;
    let insert = RowImportMode::Insert;
    let content =
        "\u{feff}twice,id,done,raw,words\r\n9,2,true,x'0a','\r\n,3,0,,\r\n8,4,,x,\"\"\r\n";
    let count = import_rows(&fixture, "t", content.as_bytes(), true, insert).await;
    assert_eq!(count.unwrap(), 3);
    let stored =
        "SELECT quote(id) || quote(words) || quote(done) || quote(raw) FROM t WHERE id > 1";
    assert_eq!(
        fixture.texts(stored),
        ["2''''1X'0A'", "3NULL0NULL", "4''NULL'x'"]
    );

    let content = b"id,words\n1,new\n5,five\n1,newer\n";
    let count = import_rows(&fixture, "t", content, true, RowImportMode::Upsert).await;
    assert_eq!(count.unwrap(), 3);
    let words = "SELECT words FROM t WHERE id IN (1, 5)";
    assert_eq!(fixture.texts(words), ["newer", "five"]);

    let failures: [(&str, &str, bool, RowImportMode, &str); 6] = [
        (
            "t",
            "id,words\n8,x\n1,x\n",
            true,
            insert,
            "line 3: UNIQUE constraint failed: t.id",
        ),
        (
            "t",
            "id,words\n8\n",
            true,
            insert,
            "line 2: 2 columns expected, 1 found",
        ),
        (
            "t",
            "id,other\n8,x\n",
            true,
            insert,
            "column \"other\" does not exist",
        ),
        (
            "t",
            "words\nx\n",
            true,
            RowImportMode::Upsert,
            "the file has no column \"id\"",
        ),
        (
            "plain",
            "7\n\n",
            false,
            insert,
            "line 2: NOT NULL constraint failed: plain.a",
        ),
        (
            "plain",
            "7\n\"8",
            false,
            insert,
            "line 2: a quote is never closed",
        ),
    ];
    for (table, content, header, mode, message) in failures {
        let error = import_rows(&fixture, table, content.as_bytes(), header, mode).await;
        assert_eq!(error.unwrap_err().message.as_deref(), Some(message));
    }
    assert_eq!(fixture.texts("SELECT quote(count(*)) FROM t"), ["5"]);
    let error = import_rows(&fixture, "plain", b"1\n", false, RowImportMode::Upsert).await;
    assert_eq!(error.unwrap_err().code, ErrorCode::RowNoKey);
    assert_eq!(
        import_rows(&fixture, "plain", b"", true, insert)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn exported_rows_can_be_imported_again() {
    let source = Fixture::new(SHOP).await;
    let csv = script(&source, &exported(&["order"], ExportFormat::Csv)).await;
    let before = contents(&source.connection());
    source.run("DELETE FROM \"order\"");
    let count = import_rows(
        &source,
        "order",
        csv.as_bytes(),
        true,
        RowImportMode::Insert,
    )
    .await;

    assert_eq!(count.unwrap(), 2);
    assert_eq!(contents(&source.connection()), before);
}
