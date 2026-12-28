mod files;
mod query;
mod transfer;

use std::{
    fs,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use ig_core::{
    ActionKind, AppError, ApprovedTableChange, CellInput, Column, ColumnDraft, ColumnKind,
    DefaultDraft, ErrorCode, Filter, FilterOp, ForeignKeyDraft, GraphForeignKey, Identity,
    IndexDraft, RowCount, RowKey, RowPage, RowSearch, RowUpdate, RowValues, Sort, SqlDriver,
    Structure, System, TableAction, TableChange, TableChangePreview, TableDraft, TableKind,
    TableMove, TablePath, TextMatch,
};
use ig_drivers::Login;
use rusqlite::{Connection, functions::FunctionFlags};
use tempfile::TempDir;

struct Fixture {
    folder: TempDir,
    driver: Arc<dyn SqlDriver>,
}

fn login(server: &str) -> Login {
    Login {
        server: server.to_owned(),
        username: String::new(),
        password: String::new(),
        database: None,
    }
}

async fn open(path: &Path) -> Result<Arc<dyn SqlDriver>, AppError> {
    let session = ig_drivers::open(System::Sqlite, login(path.to_str().unwrap())).await?;
    assert_eq!(session.server, path.to_str().unwrap());
    Ok(session.driver.sql().unwrap())
}

async fn code_of(server: &str) -> ErrorCode {
    let opened = ig_drivers::open(System::Sqlite, login(server)).await;
    opened.err().unwrap().code
}

fn at(table: &str) -> TablePath<'_> {
    TablePath {
        database: "main",
        schema: "-",
        table,
    }
}

impl Fixture {
    async fn new(statements: &str) -> Self {
        let folder = TempDir::new().unwrap();
        let path = folder.path().join("đơn hàng.db");
        let connection = Connection::open(&path).unwrap();
        connection.execute_batch(statements).unwrap();
        drop(connection);
        let driver = open(&path).await.unwrap();
        Self { folder, driver }
    }

    fn connection(&self) -> Connection {
        Connection::open(self.folder.path().join("đơn hàng.db")).unwrap()
    }

    fn run(&self, statements: &str) {
        self.connection().execute_batch(statements).unwrap();
    }

    fn texts(&self, statement: &str) -> Vec<String> {
        let connection = self.connection();
        let mut statement = connection.prepare(statement).unwrap();
        let rows = statement.query_map([], |row| row.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    }

    async fn column(&self, table: &str, name: &str) -> Column {
        let columns = self.driver.columns(at(table)).await.unwrap().columns;
        columns.into_iter().find(|c| c.name == name).unwrap()
    }

    async fn search(&self, table: &str, search: RowSearch) -> Result<RowPage, AppError> {
        self.driver.search_rows(at(table), &search).await
    }

    async fn first_column(&self, table: &str, filters: Vec<Filter>) -> Vec<String> {
        let page = self.search(table, RowSearch { filters, ..all() }).await;
        let rows = page.unwrap().rows.into_iter();
        rows.map(|row| row[0].as_ref().unwrap().text.clone())
            .collect()
    }

    async fn insert(&self, table: &str, values: RowValues) -> Result<Option<RowKey>, AppError> {
        let inserted = self.driver.insert_row(at(table), &values).await?;
        Ok(inserted.key)
    }

    async fn update(
        &self,
        table: &str,
        keys: Vec<RowKey>,
        values: RowValues,
        original: Option<Vec<(&str, Option<&str>)>>,
    ) -> Result<u64, AppError> {
        let original = original.map(|cells| {
            let cells = cells.into_iter();
            cells
                .map(|(name, text)| (name.to_owned(), text.map(str::to_owned)))
                .collect()
        });
        let update = RowUpdate {
            keys,
            values,
            original,
        };
        let updated = self.driver.update_rows(at(table), &update).await?;
        Ok(updated.affected)
    }

    async fn act(
        &self,
        action: ActionKind,
        tables: &[&str],
    ) -> Result<Vec<Option<String>>, AppError> {
        let action = TableAction {
            action,
            tables: tables.iter().map(|&name| name.to_owned()).collect(),
            cascade: false,
        };
        let results = self.driver.run_table_action("main", "-", &action).await?;
        assert_eq!(
            results.results.iter().map(|r| &r.table).collect::<Vec<_>>(),
            action.tables.iter().collect::<Vec<_>>()
        );
        Ok(results.results.into_iter().map(|r| r.error).collect())
    }

    async fn structure(&self, table: &str) -> Structure {
        self.driver.structure(at(table)).await.unwrap()
    }

    async fn change(&self, table: &str) -> TableChange {
        let structure = self.structure(table).await;
        TableChange {
            table: Some(table.to_owned()),
            draft: draft(table, &structure),
        }
    }

    async fn preview(&self, change: &TableChange) -> Result<TableChangePreview, AppError> {
        self.driver.preview_table_change("main", "-", change).await
    }

    async fn apply(&self, change: TableChange) -> Result<TableChangePreview, AppError> {
        let preview = self.preview(&change).await?;
        let approved = ApprovedTableChange {
            change,
            expected_statements: preview.statements.clone(),
        };
        let applied = self
            .driver
            .apply_table_change("main", "-", &approved)
            .await?;
        assert_eq!(applied.statements, preview.statements);
        assert_eq!(self.texts("PRAGMA integrity_check"), ["ok"]);
        Ok(preview)
    }
}

fn draft(name: &str, structure: &Structure) -> TableDraft {
    let columns = structure.columns.iter().map(|column| ColumnDraft {
        original_name: Some(column.column.name.clone()),
        name: column.column.name.clone(),
        type_name: column.column.type_name.clone(),
        nullable: column.column.nullable,
        default: match &column.default {
            Some(sql) if !column.column.generated => DefaultDraft::Expression { sql: sql.clone() },
            _ => DefaultDraft::None,
        },
        identity: column.identity.is_some(),
        comment: None,
    });
    let indexes = structure.indexes.iter().map(|index| IndexDraft {
        original_name: Some(index.name.clone()),
        name: Some(index.name.clone()),
        columns: index.columns.clone(),
        unique: index.unique,
        primary: index.primary,
    });
    let keys = structure.foreign_keys.iter().map(|key| ForeignKeyDraft {
        original_name: Some(key.name.clone()),
        name: Some(key.name.clone()),
        columns: key.columns.clone(),
        referenced_schema: key.referenced_schema.clone(),
        referenced_table: key.referenced_table.clone(),
        referenced_columns: key.referenced_columns.clone(),
        on_update: key.on_update.clone(),
        on_delete: key.on_delete.clone(),
    });
    TableDraft {
        name: name.to_owned(),
        comment: None,
        columns: columns.collect(),
        indexes: indexes.collect(),
        foreign_keys: keys.collect(),
    }
}

fn new_column(name: &str, type_name: &str) -> ColumnDraft {
    ColumnDraft {
        original_name: None,
        name: name.to_owned(),
        type_name: type_name.to_owned(),
        nullable: true,
        default: DefaultDraft::None,
        identity: false,
        comment: None,
    }
}

fn new_index(columns: &[&str], unique: bool, primary: bool) -> IndexDraft {
    IndexDraft {
        original_name: None,
        name: None,
        columns: columns.iter().map(|&name| name.to_owned()).collect(),
        unique,
        primary,
    }
}

fn column<'a>(draft: &'a mut TableDraft, name: &str) -> &'a mut ColumnDraft {
    let mut columns = draft.columns.iter_mut();
    columns.find(|column| column.name == name).unwrap()
}

fn all() -> RowSearch {
    RowSearch {
        filters: Vec::new(),
        sorts: Vec::new(),
        columns: None,
        limit: 100,
        offset: 0,
        text_limit: 1000,
    }
}

fn filter(column: &str, op: FilterOp, value: &str) -> Filter {
    Filter {
        column: Some(column.to_owned()),
        op,
        value: Some(value.to_owned()),
    }
}

fn anywhere(op: FilterOp, value: &str) -> Filter {
    Filter {
        column: None,
        op,
        value: Some(value.to_owned()),
    }
}

fn key(cells: &[(&str, &str)]) -> RowKey {
    let cells = cells.iter();
    RowKey(
        cells
            .map(|&(name, text)| (name.to_owned(), Some(text.to_owned())))
            .collect(),
    )
}

fn text(text: &str) -> CellInput {
    CellInput::Value {
        text: text.to_owned(),
    }
}

fn expression(sql: &str) -> CellInput {
    CellInput::Expression {
        sql: sql.to_owned(),
    }
}

fn values<const N: usize>(cells: [(&str, CellInput); N]) -> RowValues {
    let cells = cells.into_iter();
    cells
        .map(|(name, input)| (name.to_owned(), input))
        .collect()
}

fn shown(page: &RowPage) -> Vec<Vec<Option<&str>>> {
    let rows = page.rows.iter();
    rows.map(|row| {
        let cells = row.iter();
        cells
            .map(|cell| cell.as_ref().map(|cell| cell.text.as_str()))
            .collect()
    })
    .collect()
}

#[tokio::test]
async fn opens_only_sqlite_files_and_never_creates_one() {
    let folder = TempDir::new().unwrap();
    let missing = folder.path().join("missing.db");
    let other = folder.path().join("other.db");
    fs::write(&other, "not a database, only text ".repeat(100)).unwrap();
    let short = folder.path().join("short.db");
    fs::write(&short, "short").unwrap();
    let empty = folder.path().join("empty.db");
    fs::write(&empty, "").unwrap();

    assert_eq!(
        open(&missing).await.err().unwrap().code,
        ErrorCode::FileNotFound
    );
    assert!(!missing.exists());
    for path in [&other, &short] {
        let error = open(path).await.err().unwrap();
        assert_eq!(error.code, ErrorCode::FileNotADatabase, "{path:?}");
    }
    assert_eq!(
        open(folder.path()).await.err().unwrap().code,
        ErrorCode::FileNotADatabase
    );
    assert_eq!(code_of("relative.db").await, ErrorCode::FileNotFound);
    assert_eq!(
        code_of("~/no such folder/no such file.db").await,
        ErrorCode::FileNotFound
    );
    assert_eq!(code_of(" ").await, ErrorCode::RequestInvalid);
    let as_uri = format!("file:{}?mode=rwc", missing.display());
    assert_eq!(code_of(&as_uri).await, ErrorCode::FileNotFound);
    assert!(!missing.exists());

    let driver = open(&empty).await.unwrap();
    assert_eq!(driver.tables("main", "-").await.unwrap(), []);
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 3);
}

#[tokio::test]
async fn reports_a_file_that_is_deleted_later() {
    let fixture = Fixture::new("CREATE TABLE t (a)").await;
    let path = fixture.folder.path().join("đơn hàng.db");
    fs::remove_file(&path).unwrap();

    let error = fixture.driver.tables("main", "-").await.unwrap_err();

    assert_eq!(error.code, ErrorCode::FileNotFound);
    assert!(!path.exists());
}

#[tokio::test]
async fn lists_the_only_database_and_its_tables() {
    let fixture = Fixture::new(
        "CREATE TABLE item (id INTEGER PRIMARY KEY, name TEXT);
        CREATE INDEX item_name ON item (name);
        INSERT INTO item (name) VALUES ('a'), ('b'), ('c');
        CREATE TABLE pair (a, b, PRIMARY KEY (a, b)) WITHOUT ROWID;
        INSERT INTO pair VALUES (1, 1), (1, 2);
        CREATE VIEW names AS SELECT name FROM item;
        CREATE VIRTUAL TABLE note USING fts5(body);",
    )
    .await;
    let driver = &fixture.driver;

    let databases = driver.databases().await.unwrap();
    assert_eq!(
        databases.iter().map(|d| &d.name).collect::<Vec<_>>(),
        ["main"]
    );
    assert_eq!(driver.database_sizes().await.unwrap(), []);
    let refused = driver.delete_database("main", true).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Unsupported);
    let schemas = driver.schemas("main").await.unwrap();
    assert_eq!((schemas[0].name.as_str(), schemas[0].table_count), ("-", 4));
    assert!(schemas[0].is_default);
    let error = driver.tables("other", "-").await.unwrap_err();
    assert_eq!(error.code, ErrorCode::DatabaseNotFound);
    assert_eq!(driver.tables("main", "public").await.unwrap(), []);

    let tables = driver.tables("main", "-").await.unwrap();
    let listed: Vec<_> = tables
        .iter()
        .map(|table| (table.name.as_str(), table.kind, table.row_estimate))
        .collect();
    assert_eq!(
        listed,
        [
            ("item", TableKind::Table, Some(3)),
            ("names", TableKind::View, None),
            ("note", TableKind::Table, None),
            ("pair", TableKind::Table, Some(2)),
        ]
    );
    assert_eq!(tables[0].index_bytes, Some(4096));
    assert_eq!(tables[0].total_bytes, Some(8192));
}

#[tokio::test]
async fn describes_columns_and_picks_the_row_key() {
    let fixture = Fixture::new(
        "CREATE TABLE shop (code TEXT PRIMARY KEY);
        CREATE TABLE plain (rowid TEXT, a INT NOT NULL DEFAULT 5, b AS (a * 2));
        CREATE TABLE taken (rowid, _rowid_, oid);
        CREATE TABLE full (
            id INTEGER PRIMARY KEY, shop TEXT REFERENCES shop, done BOOLEAN, at DATETIME,
            price DECIMAL(10, 2), data JSON, raw BLOB, anything
        );
        CREATE TABLE pair (b INT, a INT, PRIMARY KEY (a, b)) WITHOUT ROWID;
        CREATE VIEW v AS SELECT code FROM shop;",
    )
    .await;
    let row_key = async |table| fixture.driver.columns(at(table)).await.unwrap().row_key;

    assert_eq!(row_key("shop").await, ["code"]);
    assert_eq!(row_key("plain").await, ["_rowid_"]);
    assert_eq!(row_key("taken").await, [""; 0]);
    assert_eq!(row_key("full").await, ["id"]);
    assert_eq!(row_key("pair").await, ["a", "b"]);
    assert_eq!(row_key("v").await, [""; 0]);

    let columns = fixture.driver.columns(at("full")).await.unwrap().columns;
    let kinds: Vec<_> = columns.iter().map(|column| column.kind).collect();
    assert_eq!(
        kinds,
        [
            ColumnKind::Number,
            ColumnKind::Text,
            ColumnKind::Boolean,
            ColumnKind::Timestamp,
            ColumnKind::Number,
            ColumnKind::Json,
            ColumnKind::Binary,
            ColumnKind::Other,
        ]
    );
    let reference = columns[1].references.as_ref().unwrap();
    assert_eq!(
        (reference.table.as_str(), reference.column.as_str()),
        ("shop", "code")
    );
    assert!(!columns[0].nullable && columns[0].has_default);
    assert!(fixture.column("shop", "code").await.nullable);
    assert!(!fixture.column("pair", "a").await.nullable);
    assert!(fixture.column("plain", "b").await.generated);
    assert!(fixture.column("plain", "a").await.has_default);
    let error = fixture.driver.columns(at("none")).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::TableNotFound);
}

#[tokio::test]
async fn keeps_the_storage_class_of_values() {
    let fixture = Fixture::new(
        "CREATE TABLE kept (id INTEGER PRIMARY KEY, words TEXT, number INT, anything, done BOOLEAN);
        INSERT INTO kept VALUES (1, '1', 1, '1', 1), (2, x'01', 'one', x'00ff', 0),
            (3, 'x', 1.5, 2.0, 'maybe');",
    )
    .await;
    let page = fixture.search("kept", all()).await.unwrap();
    assert_eq!(
        shown(&page),
        [
            [Some("1"), Some("1"), Some("1"), Some("1"), Some("true")],
            [
                Some("2"),
                Some("x'01'"),
                Some("one"),
                Some("x'00ff'"),
                Some("false")
            ],
            [
                Some("3"),
                Some("x"),
                Some("1.5"),
                Some("2.0"),
                Some("maybe")
            ],
        ]
    );

    let row = values([
        ("words", text("007")),
        ("number", text("8")),
        ("anything", text("9")),
        ("done", text("true")),
    ]);
    let inserted = fixture.insert("kept", row).await.unwrap().unwrap();
    assert_eq!(inserted, key(&[("id", "4")]));
    let row = values([
        ("words", text("12")),
        ("number", text("13")),
        ("anything", text("14")),
        ("done", text("false")),
    ]);
    let keys = vec![key(&[("id", "1")]), key(&[("id", "4")])];
    assert_eq!(fixture.update("kept", keys, row, None).await.unwrap(), 2);
    let blob = values([("anything", text("x'0a'"))]);
    let second = vec![key(&[("id", "2")])];
    fixture.update("kept", second, blob, None).await.unwrap();

    assert_eq!(
        fixture.texts(
            "SELECT typeof(words) || ' ' || typeof(number) || ' ' || typeof(anything) || ' ' ||
                quote(words) || ' ' || quote(number) || ' ' || quote(anything) || ' ' || quote(done)
            FROM kept WHERE id <> 3 ORDER BY id"
        ),
        [
            "text integer text '12' 13 '14' 0",
            "blob text blob X'01' 'one' X'0A' 0",
            "text integer integer '12' 13 14 0",
        ]
    );
}

#[tokio::test]
async fn shows_only_stored_zero_and_one_as_boolean() {
    let fixture = Fixture::new(
        "CREATE TABLE b (id INTEGER PRIMARY KEY, done BOOLEAN);
        INSERT INTO b VALUES (1, 0), (2, 1), (3, 2), (4, 'yes'), (5, NULL), (6, '1'), (7, 'true');",
    )
    .await;
    let page = fixture.search("b", all()).await.unwrap();
    let done: Vec<_> = shown(&page).iter().map(|row| row[1]).collect();
    assert_eq!(
        done,
        [
            Some("false"),
            Some("true"),
            Some("2"),
            Some("yes"),
            None,
            Some("true"),
            Some("true"),
        ]
    );

    for (id, value) in [
        ("3", "true"),
        ("4", "false"),
        ("5", "1"),
        ("7", "true"),
        ("1", "no"),
    ] {
        let row = values([("done", text(value))]);
        let keys = vec![key(&[("id", id)])];
        fixture.update("b", keys, row, None).await.unwrap();
    }
    fixture
        .insert("b", values([("done", text("false"))]))
        .await
        .unwrap();
    assert_eq!(
        fixture.texts("SELECT typeof(done) || ' ' || quote(done) FROM b ORDER BY id"),
        [
            "text 'no'",
            "integer 1",
            "integer 1",
            "integer 0",
            "integer 1",
            "integer 1",
            "integer 1",
            "integer 0",
        ]
    );
}

#[tokio::test]
async fn respects_strict_tables() {
    let fixture =
        Fixture::new("CREATE TABLE strict_one (id INT PRIMARY KEY, n INT, b BLOB, a ANY) STRICT;")
            .await;
    let row = values([
        ("id", text("1")),
        ("n", text("2")),
        ("b", text("x'ff'")),
        ("a", text("3")),
    ]);
    fixture.insert("strict_one", row).await.unwrap();
    let wrong = values([("id", text("2")), ("n", text("two"))]);
    let error = fixture.insert("strict_one", wrong).await.unwrap_err();

    assert_eq!(error.code, ErrorCode::QueryFailed);
    assert!(
        error
            .message
            .unwrap()
            .contains("cannot store TEXT value in INT column")
    );
    let stored = "SELECT typeof(n) || typeof(b) || typeof(a) FROM strict_one";
    assert_eq!(fixture.texts(stored), ["integerblobinteger"]);
}

#[tokio::test]
async fn filters_by_what_is_shown() {
    let fixture = Fixture::new(
        "CREATE TABLE f (id INTEGER PRIMARY KEY, words TEXT, n INT, anything, raw BLOB, done BOOLEAN);
        INSERT INTO f VALUES
            (1, 'Đường Lê', 10, 5, x'41', 1),
            (2, '50%_a\\b', 9, '5', NULL, 0),
            (3, NULL, NULL, x'05', x'42', NULL),
            (4, 'a,b', 'ten', 5.0, 'text', 1);",
    )
    .await;
    let cases = [
        (filter("words", FilterOp::Contains, "đường"), "1"),
        (filter("words", FilterOp::Contains, "%_A\\"), "2"),
        (filter("words", FilterOp::StartsWith, "ĐƯỜNG l"), "1"),
        (filter("words", FilterOp::Contains, ""), "1 2 4"),
        (filter("n", FilterOp::Lt, "10"), "2"),
        (filter("n", FilterOp::Eq, "10"), "1"),
        (filter("n", FilterOp::Eq, "ten"), "4"),
        (filter("n", FilterOp::Contains, "0"), "1"),
        (filter("anything", FilterOp::Eq, "5"), "1 2 4"),
        (filter("anything", FilterOp::Eq, "x'05'"), "3"),
        (filter("raw", FilterOp::Eq, "x'41'"), "1"),
        (filter("raw", FilterOp::Eq, "text"), "4"),
        (filter("done", FilterOp::Eq, "true"), "1 4"),
        (filter("done", FilterOp::Ne, "true"), "2"),
        (filter("words", FilterOp::In, "\"a,b\", Đường Lê"), "1 4"),
        (filter("words", FilterOp::Ne, "a,b"), "1 2"),
        (anywhere(FilterOp::Eq, "9"), "2"),
        (anywhere(FilterOp::Contains, "TEN"), "4"),
        (anywhere(FilterOp::Ne, "10"), "2 3 4"),
        (anywhere(FilterOp::IsNull, ""), "2 3"),
        (anywhere(FilterOp::IsNotNull, ""), "1 4"),
    ];

    for (filter, expected) in cases {
        let count = fixture
            .driver
            .count_rows(at("f"), std::slice::from_ref(&filter));
        let count = count.await.unwrap();
        let found = fixture.first_column("f", vec![filter.clone()]).await;

        assert_eq!(found.join(" "), expected, "{filter:?}");
        assert_eq!((count.count, count.exact), (found.len() as i64, true));
    }
    for wrong in [
        filter("words", FilterOp::In, " , "),
        Filter {
            value: None,
            ..filter("words", FilterOp::Eq, "")
        },
    ] {
        let search = RowSearch {
            filters: vec![wrong],
            ..all()
        };
        let error = fixture.search("f", search).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::RequestInvalid);
    }
}

#[tokio::test]
async fn shows_sql_that_finds_the_same_rows() {
    let fixture = Fixture::new(
        "CREATE TABLE \"a\"\"b\" (id INTEGER PRIMARY KEY, w TEXT, raw);
        INSERT INTO \"a\"\"b\" VALUES (1, 'it''s 5%', x'01'), (2, 'other', 3), (3, 'IT''S 5%', 3);",
    )
    .await;
    let search = RowSearch {
        filters: vec![
            filter("w", FilterOp::Contains, "it's 5%"),
            filter("raw", FilterOp::In, "x'01',3"),
        ],
        sorts: vec![Sort {
            column: "w".to_owned(),
            descending: true,
        }],
        columns: Some(vec!["w".to_owned()]),
        limit: 1,
        ..all()
    };
    let page = fixture.search("a\"b", search).await.unwrap();

    assert!(page.has_more);
    assert_eq!(page.keys, Some(vec![key(&[("id", "1")])]));
    assert_eq!(
        page.sql,
        "SELECT \"w\" FROM \"a\"\"b\" WHERE \"w\" LIKE '%it''s 5\\%%' ESCAPE '\\' \
        AND \"raw\" IN ('x''01''', x'01', '3', 3) ORDER BY \"w\" DESC, \"id\" LIMIT 1"
    );
    assert_eq!(fixture.texts(&page.sql), ["it's 5%"]);
}

#[tokio::test]
async fn cuts_long_text_but_reads_whole_rows() {
    let fixture =
        Fixture::new("CREATE TABLE long (a TEXT); INSERT INTO long VALUES ('đường dài');").await;
    let search = RowSearch {
        text_limit: 5,
        ..all()
    };
    let page = fixture.search("long", search).await.unwrap();
    let cell = page.rows[0][0].as_ref().unwrap();
    assert_eq!((cell.text.as_str(), cell.truncated), ("đường", true));

    let row = fixture
        .driver
        .get_row(at("long"), &page.keys.unwrap()[0])
        .await;
    let cell = row.unwrap().cells[0].clone().unwrap();
    assert_eq!((cell.text.as_str(), cell.truncated), ("đường dài", false));
    let missing = fixture
        .driver
        .get_row(at("long"), &key(&[("rowid", "9")]))
        .await;
    assert_eq!(missing.unwrap_err().code, ErrorCode::RowNotFound);
}

#[tokio::test]
async fn edits_rows_and_stops_when_they_changed() {
    let fixture = Fixture::new(
        "CREATE TABLE e (a TEXT DEFAULT 'usual', b INT);
        INSERT INTO e VALUES ('one', 1), ('two', 2), ('three', 3);
        CREATE TABLE no_key (rowid, _rowid_, oid);
        INSERT INTO no_key VALUES (1, 2, 3);",
    )
    .await;
    let first = || vec![key(&[("rowid", "1")])];

    let inserted = fixture.insert("e", RowValues::new()).await.unwrap();
    assert_eq!(inserted, Some(key(&[("rowid", "4")])));
    let row = values([
        ("a", CellInput::Default),
        ("b", expression("abs(-7) -- seven")),
    ]);
    fixture.insert("e", row).await.unwrap();

    let original = || Some(vec![("a", Some("one")), ("b", Some("1"))]);
    let change = |b: &str| values([("b", text(b))]);
    fixture
        .update("e", first(), change("10"), original())
        .await
        .unwrap();
    let error = fixture.update("e", first(), change("11"), original()).await;
    assert_eq!(error.unwrap_err().code, ErrorCode::RowChanged);
    let both = vec![key(&[("rowid", "2")]), key(&[("rowid", "99")])];
    let error = fixture.update("e", both.clone(), change("12"), None).await;
    assert_eq!(error.unwrap_err().code, ErrorCode::RowNotFound);
    let reset = values([("a", CellInput::Default), ("b", CellInput::Default)]);
    fixture.update("e", first(), reset, None).await.unwrap();
    let error = fixture.driver.delete_rows(at("e"), &both).await;
    assert_eq!(error.unwrap_err().code, ErrorCode::RowNotFound);
    let third = [key(&[("rowid", "3")]), key(&[("rowid", "3")])];
    let deleted = fixture.driver.delete_rows(at("e"), &third).await.unwrap();
    assert_eq!(deleted.affected, 1);

    let rows = "SELECT rowid || ' ' || quote(a) || ' ' || quote(b) FROM e";
    assert_eq!(
        fixture.texts(rows),
        [
            "1 'usual' NULL",
            "2 'two' 2",
            "4 'usual' NULL",
            "5 'usual' 7"
        ]
    );

    let error = fixture
        .update("no_key", first(), RowValues::new(), None)
        .await;
    assert_eq!(error.unwrap_err().code, ErrorCode::RequestInvalid);
    let error = fixture.driver.delete_rows(at("no_key"), &first()).await;
    assert_eq!(error.unwrap_err().code, ErrorCode::RowNoKey);
    assert_eq!(
        fixture.insert("no_key", RowValues::new()).await.unwrap(),
        None
    );
}

#[tokio::test]
async fn an_expression_cannot_start_another_statement() {
    let fixture = Fixture::new("CREATE TABLE x (a); INSERT INTO x VALUES (1);").await;

    for sql in [
        "1); DELETE FROM x; --",
        "1); ATTACH 'new.db' AS n; --",
        "nothing(1)",
    ] {
        let result = fixture.insert("x", values([("a", expression(sql))])).await;
        assert_eq!(result.unwrap_err().code, ErrorCode::QueryFailed, "{sql}");
    }

    assert_eq!(fixture.texts("SELECT quote(a) FROM x"), ["1"]);
}

#[tokio::test]
async fn deletes_rows_that_reference_each_other() {
    let fixture = Fixture::new(
        "CREATE TABLE tree (id INTEGER PRIMARY KEY, up INT REFERENCES tree ON DELETE CASCADE);
        INSERT INTO tree VALUES (1, NULL), (2, 1), (3, 2);
        CREATE TABLE used (id INTEGER PRIMARY KEY);
        CREATE TABLE user (id INT REFERENCES used);
        INSERT INTO used VALUES (1); INSERT INTO user VALUES (1);",
    )
    .await;
    let keys = [key(&[("id", "1")]), key(&[("id", "2")])];
    let deleted = fixture.driver.delete_rows(at("tree"), &keys).await.unwrap();
    assert_eq!(deleted.affected, 2);
    assert_eq!(fixture.texts("SELECT quote(id) FROM tree"), [""; 0]);

    let error = fixture
        .driver
        .delete_rows(at("used"), &keys[..1])
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::QueryFailed);
    assert!(
        error
            .message
            .unwrap()
            .contains("FOREIGN KEY constraint failed")
    );
}

#[tokio::test]
async fn counts_slow_filters_only_for_a_while() {
    let fixture = Fixture::new(
        "CREATE TABLE digit (n INT);
        INSERT INTO digit VALUES (0), (1), (2), (3), (4), (5), (6), (7), (8), (9);
        CREATE VIEW many AS SELECT a.n FROM digit a, digit b, digit c, digit d, digit e, digit f,
            digit g, digit h, digit i, digit j;",
    )
    .await;
    let started = Instant::now();
    let found = fixture.driver.count_rows(at("many"), &[]).await.unwrap();

    assert!(!found.exact && found.count > 0);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(
        fixture.driver.count_rows(at("digit"), &[]).await.unwrap(),
        RowCount {
            count: 10,
            exact: true,
        }
    );
}

#[tokio::test]
async fn stops_the_work_when_nobody_waits_for_it() {
    let fixture = Fixture::new("CREATE TABLE t (a); INSERT INTO t VALUES (1);").await;
    let slow = values([(
        "a",
        expression(
            "SELECT max(n) FROM (WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c)
            SELECT n FROM c)",
        ),
    )]);
    let insert = fixture.driver.insert_row(at("t"), &slow);
    assert!(
        tokio::time::timeout(Duration::from_millis(300), insert)
            .await
            .is_err()
    );

    let started = Instant::now();
    fixture
        .insert("t", values([("a", text("2"))]))
        .await
        .unwrap();

    assert!(started.elapsed() < Duration::from_secs(3));
    assert_eq!(fixture.texts("SELECT quote(a) FROM t"), ["1", "2"]);
}

#[tokio::test]
async fn waits_for_another_program_that_writes() {
    let fixture = Fixture::new("CREATE TABLE t (a)").await;
    let other = fixture.connection();
    other
        .execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (1)")
        .unwrap();
    let release = tokio::task::spawn_blocking(move || {
        std::thread::sleep(Duration::from_millis(500));
        other.execute_batch("COMMIT").unwrap();
    });

    fixture
        .insert("t", values([("a", text("2"))]))
        .await
        .unwrap();
    release.await.unwrap();
    assert_eq!(fixture.texts("SELECT quote(a) FROM t"), ["1", "2"]);

    let other = fixture.connection();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    let error = fixture.insert("t", RowValues::new()).await.unwrap_err();
    assert_eq!(error.message.as_deref(), Some("database is locked"));
}

#[tokio::test]
async fn finds_text_in_every_table() {
    let fixture = Fixture::new(
        "CREATE TABLE a (id INTEGER PRIMARY KEY, name TEXT, note);
        INSERT INTO a (name, note) VALUES ('Áo dài', 'x'), ('áo', 'ÁO'), ('quần', 3);
        CREATE TABLE b (n INT); INSERT INTO b VALUES (1);
        CREATE VIEW v AS SELECT name FROM a;",
    )
    .await;
    let found = fixture
        .driver
        .find_text("main", "-", "áo", 100)
        .await
        .unwrap();

    let found_in = |column: &str, count| TextMatch {
        table: "a".to_owned(),
        column: column.to_owned(),
        count,
    };
    assert_eq!(found.matches, [found_in("name", 2), found_in("note", 1)]);
    assert_eq!(found.skipped, [""; 0]);
}

#[tokio::test]
async fn runs_table_actions() {
    let fixture = Fixture::new(
        "CREATE TABLE one (id INTEGER PRIMARY KEY); INSERT INTO one VALUES (1);
        CREATE TABLE two (id INT REFERENCES one); INSERT INTO two VALUES (1);
        CREATE VIEW v AS SELECT * FROM one;",
    )
    .await;
    let failed = fixture.act(ActionKind::Truncate, &["one"]).await.unwrap();
    let message = failed[0].as_deref().unwrap();
    assert!(
        message.contains("foreign key of table \"two\""),
        "{message}"
    );
    let count = "SELECT quote(count(*)) FROM";
    assert_eq!(fixture.texts(&format!("{count} one")), ["1"]);

    let maintained = [ActionKind::Vacuum, ActionKind::Analyze];
    for action in maintained {
        let results = fixture.act(action, &["one", "two"]).await.unwrap();
        assert_eq!(results, [None, None], "{action:?}");
    }
    let results = fixture
        .act(ActionKind::Truncate, &["one", "two"])
        .await
        .unwrap();
    assert_eq!(results, [None, None]);
    assert_eq!(fixture.texts(&format!("{count} one, two")), ["0"]);
    let results = fixture
        .act(ActionKind::Drop, &["one", "v", "two"])
        .await
        .unwrap();
    assert_eq!(results, [None, None, None]);
    assert_eq!(fixture.driver.tables("main", "-").await.unwrap(), []);
    let error = fixture.act(ActionKind::Drop, &["one"]).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::TableNotFound);
    assert_eq!(error.message.as_deref(), Some("one"));
}

const SHOP: &str = "\
CREATE TABLE shop (id INTEGER PRIMARY KEY AUTOINCREMENT, code TEXT NOT NULL UNIQUE COLLATE NOCASE);
CREATE TABLE \"order\" (
    id INTEGER PRIMARY KEY,
    shop_id INT NOT NULL REFERENCES Shop ON DELETE CASCADE,
    total DECIMAL(10, 2) DEFAULT 0 CHECK (total >= 0),
    doubled AS (total * 2) STORED,
    note TEXT DEFAULT 'none',
    CONSTRAINT one_note UNIQUE (shop_id, note)
);
CREATE INDEX order_note ON \"order\" (note);
CREATE INDEX order_big ON \"order\" (total DESC) WHERE total > 100;
CREATE TRIGGER order_added AFTER INSERT ON \"ORDER\" BEGIN
    UPDATE shop SET code = code WHERE id = NEW.shop_id;
END;
CREATE VIEW notes AS SELECT note, total FROM \"order\";
INSERT INTO shop VALUES (1, 'a'), (7, 'b');
DELETE FROM shop WHERE id = 7;
INSERT INTO \"order\" (id, shop_id, total, note) VALUES (5, 1, 10, 'x'), (9, 1, 200.5, NULL);";

#[tokio::test]
async fn reads_the_structure_and_the_graph() {
    let fixture = Fixture::new(SHOP).await;
    let structure = fixture.structure("order").await;

    let indexes: Vec<_> = structure
        .indexes
        .iter()
        .map(|index| (index.name.as_str(), index.columns.join(","), index.unique))
        .collect();
    assert_eq!(
        indexes,
        [
            ("order_pkey", "id".to_owned(), true),
            ("one_note", "shop_id,note".to_owned(), true),
            ("order_big", "total".to_owned(), false),
            ("order_note", "note".to_owned(), false),
        ]
    );
    let key = &structure.foreign_keys[0];
    assert_eq!(key.name, "order_shop_id_fkey");
    assert_eq!(
        (key.referenced_table.as_str(), key.on_delete.as_str()),
        ("shop", "CASCADE")
    );
    assert_eq!(key.referenced_columns, ["id"]);
    assert_eq!(structure.checks[0].definition, "CHECK (total >= 0)");
    assert_eq!(structure.triggers[0].name, "order_added");
    assert_eq!(structure.columns[3].default.as_deref(), Some("total * 2"));
    assert_eq!(structure.create_sql.matches("\n\n").count(), 3);

    let shop = fixture.structure("shop").await;
    assert_eq!(shop.columns[0].identity, Some(Identity::ByDefault));
    assert_eq!(shop.columns[1].collation.as_deref(), Some("NOCASE"));
    assert_eq!(shop.referenced_by[0].name, "order_shop_id_fkey");
    let view = fixture.structure("notes").await;
    assert_eq!(view.kind, TableKind::View);
    let query = "SELECT note, total FROM \"order\"";
    assert_eq!(view.view_definition.as_deref(), Some(query));

    let graph = fixture.driver.graph("main", "-").await.unwrap();
    let tables: Vec<_> = graph
        .tables
        .iter()
        .map(|table| table.name.as_str())
        .collect();
    assert_eq!(tables, ["order", "shop"]);
    assert_eq!(
        graph.foreign_keys,
        [GraphForeignKey {
            name: "order_shop_id_fkey".to_owned(),
            table: "order".to_owned(),
            columns: vec!["shop_id".to_owned()],
            referenced_schema: "-".to_owned(),
            referenced_table: "shop".to_owned(),
            referenced_columns: vec!["id".to_owned()],
            on_update: "NO ACTION".to_owned(),
            on_delete: "CASCADE".to_owned(),
            unique: false,
        }]
    );
}

#[tokio::test]
async fn an_unchanged_draft_changes_nothing() {
    let fixture = Fixture::new(SHOP).await;

    for table in ["shop", "order"] {
        let change = fixture.change(table).await;
        let preview = fixture.preview(&change).await.unwrap();
        assert_eq!(preview.statements, [""; 0], "{table}");
        assert!(!preview.destructive);
    }
}

#[tokio::test]
async fn creates_a_table() {
    let fixture = Fixture::new(SHOP).await;
    let mut draft = TableDraft {
        name: "new \"one\"".to_owned(),
        comment: None,
        columns: vec![
            new_column("id", "INTEGER"),
            new_column("shop", "INTEGER"),
            new_column("name", "TEXT"),
            new_column("at", "DATETIME"),
        ],
        indexes: vec![
            new_index(&["id"], true, true),
            new_index(&["name"], true, false),
        ],
        foreign_keys: vec![ForeignKeyDraft {
            original_name: None,
            name: None,
            columns: vec!["shop".to_owned()],
            referenced_schema: "-".to_owned(),
            referenced_table: "shop".to_owned(),
            referenced_columns: vec!["id".to_owned()],
            on_update: "NO ACTION".to_owned(),
            on_delete: "SET NULL".to_owned(),
        }],
    };
    draft.columns[0].identity = true;
    draft.columns[0].nullable = false;
    draft.columns[2].nullable = false;
    draft.columns[2].default = DefaultDraft::Value {
        text: "it's".to_owned(),
    };
    draft.columns[3].default = DefaultDraft::Expression {
        sql: "CURRENT_TIMESTAMP".to_owned(),
    };
    let change = TableChange { table: None, draft };
    let preview = fixture.apply(change.clone()).await.unwrap();

    assert_eq!(preview.statements.len(), 2, "{preview:?}");
    let row = fixture
        .insert("new \"one\"", RowValues::new())
        .await
        .unwrap();
    assert_eq!(row, Some(key(&[("id", "1")])));
    let structure = fixture.structure("new \"one\"").await;
    assert_eq!(structure.columns[0].identity, Some(Identity::ByDefault));
    assert_eq!(structure.foreign_keys[0].on_delete, "SET NULL");
    assert_eq!(structure.indexes.len(), 2);
    let error = fixture.preview(&change).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::TableExists);
}

#[tokio::test]
async fn adds_and_renames_without_copying_rows() {
    let fixture = Fixture::new(SHOP).await;
    let mut change = fixture.change("order").await;
    change.draft.name = "Order".to_owned();
    column(&mut change.draft, "note").name = "words".to_owned();
    for index in &mut change.draft.indexes {
        for name in &mut index.columns {
            if name == "note" {
                *name = "words".to_owned();
            }
        }
    }
    let mut added = new_column("done", "BOOLEAN");
    added.nullable = false;
    added.default = DefaultDraft::Value {
        text: "false".to_owned(),
    };
    change.draft.columns.push(added);
    let preview = fixture.apply(change).await.unwrap();

    assert!(!preview.destructive);
    let copies = |s: &String| s.starts_with("DROP TABLE") || s.starts_with("INSERT");
    assert!(!preview.statements.iter().any(copies), "{preview:?}");
    let rows = "SELECT id || ' ' || quote(words) || ' ' || quote(done) FROM \"Order\"";
    assert_eq!(fixture.texts(rows), ["5 'x' 0", "9 NULL 0"]);
    assert_eq!(
        fixture.texts("SELECT quote(words) FROM notes ORDER BY words DESC"),
        ["'x'", "NULL"]
    );
    let indexes = fixture.structure("Order").await.indexes;
    assert!(
        indexes
            .iter()
            .any(|index| index.name == "order_note" && index.columns == ["words"])
    );
}

#[tokio::test]
async fn swaps_column_names() {
    let fixture = Fixture::new("CREATE TABLE s (a, b); INSERT INTO s VALUES (1, 2);").await;
    let mut change = fixture.change("s").await;
    change.draft.columns[0].name = "b".to_owned();
    change.draft.columns[1].name = "a".to_owned();
    fixture.apply(change).await.unwrap();

    assert_eq!(fixture.texts("SELECT quote(a) || quote(b) FROM s"), ["21"]);
}

#[tokio::test]
async fn rebuilds_a_table_and_keeps_everything_else() {
    let fixture = Fixture::new(SHOP).await;
    let mut change = fixture.change("order").await;
    column(&mut change.draft, "note").nullable = false;
    column(&mut change.draft, "note").default = DefaultDraft::Value {
        text: "empty".to_owned(),
    };
    let refused = fixture.apply(change.clone()).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::QueryFailed);
    let message = refused.message.unwrap();
    assert!(message.contains("NOT NULL constraint failed"), "{message}");
    assert_eq!(
        fixture.texts("SELECT name FROM sqlite_schema WHERE name LIKE 'new%'"),
        [""; 0]
    );

    fixture.run("UPDATE \"order\" SET note = 'y' WHERE note IS NULL");
    let before = fixture.structure("order").await;
    let preview = fixture.apply(change).await.unwrap();
    assert!(!preview.destructive);
    let after = fixture.structure("order").await;

    let note = after
        .columns
        .iter()
        .find(|c| c.column.name == "note")
        .unwrap();
    assert!(!note.column.nullable);
    assert_eq!(note.default.as_deref(), Some("'empty'"));
    assert_eq!(after.indexes, before.indexes);
    assert_eq!(after.foreign_keys, before.foreign_keys);
    assert_eq!(after.checks, before.checks);
    assert_eq!(after.triggers, before.triggers);
    let rows = "SELECT id || ' ' || total || ' ' || doubled || ' ' || note FROM \"order\"";
    assert_eq!(fixture.texts(rows), ["5 10 20 x", "9 200.5 401.0 y"]);
    assert_eq!(fixture.texts("SELECT note FROM notes"), ["x", "y"]);
}

#[tokio::test]
async fn a_dropped_column_never_turns_into_text() {
    for (rest, index) in [
        ("", "CREATE INDEX i ON t (a) WHERE \"b\" > 0"),
        ("", "CREATE INDEX i ON t (lower(\"b\"))"),
        (", CHECK (\"b\" > 0)", "CREATE INDEX i ON t (a)"),
        (", d AS (\"b\" || 'x')", "CREATE INDEX i ON t (a)"),
    ] {
        let fixture = Fixture::new(&format!(
            "CREATE TABLE t (a INT, b INT, c INT{rest}); {index};
            INSERT INTO t (a, b, c) VALUES (1, 2, 3);"
        ))
        .await;
        let before = fixture.texts("SELECT sql FROM sqlite_schema");
        let mut change = fixture.change("t").await;
        change.draft.columns.retain(|column| column.name != "b");
        let error = fixture.apply(change).await.unwrap_err();

        assert_eq!(error.code, ErrorCode::QueryFailed, "{rest} {index}");
        let message = error.message.unwrap();
        assert!(message.contains("no such column: \"b\""), "{message}");
        assert_eq!(fixture.texts("SELECT sql FROM sqlite_schema"), before);
        assert_eq!(fixture.texts("SELECT quote(b) FROM t"), ["2"]);
    }
}

#[tokio::test]
async fn text_in_double_quotes_only_stops_a_rebuild() {
    let fixture = Fixture::new(
        "CREATE TABLE old (a INT, state TEXT CHECK (state IN (\"open\", \"closed\")));
        CREATE INDEX old_open ON old (a) WHERE state = \"open\";
        CREATE TABLE other (a INT, b INT);
        INSERT INTO old VALUES (1, 'open'); INSERT INTO other VALUES (1, 2);",
    )
    .await;
    let before = fixture.texts("SELECT sql FROM sqlite_schema");

    let mut rebuilt = fixture.change("old").await;
    column(&mut rebuilt.draft, "a").type_name = "TEXT".to_owned();
    let error = fixture.apply(rebuilt).await.unwrap_err();
    let message = error.message.unwrap();
    assert!(message.contains("\"open\""), "{message}");
    assert!(message.contains("single-quotes"), "{message}");
    assert_eq!(fixture.texts("SELECT sql FROM sqlite_schema"), before);

    let mut dropped = fixture.change("other").await;
    dropped.draft.columns.remove(1);
    fixture.apply(dropped).await.unwrap();
    let mut change = fixture.change("old").await;
    change.draft.columns.push(new_column("note", "TEXT"));
    column(&mut change.draft, "a").name = "place".to_owned();
    fixture.apply(change).await.unwrap();

    let values = |state| values([("place", text("7")), ("state", text(state))]);
    fixture.insert("old", values("closed")).await.unwrap();
    assert!(fixture.insert("old", values("lost")).await.is_err());
    let indexes = fixture.structure("old").await.indexes;
    assert_eq!(indexes[0].name, "old_open");
    assert_eq!(fixture.texts("PRAGMA integrity_check"), ["ok"]);
}

#[tokio::test]
async fn an_index_that_cannot_be_kept_stops_a_rebuild() {
    let fixture = Fixture::new("CREATE TABLE t (a TEXT, b INT);").await;
    let connection = fixture.connection();
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    connection
        .create_scalar_function("elsewhere", 1, flags, |context| context.get::<String>(0))
        .unwrap();
    connection
        .execute_batch("CREATE INDEX i ON t (elsewhere(a))")
        .unwrap();
    let mut change = fixture.change("t").await;
    column(&mut change.draft, "b").type_name = "TEXT".to_owned();
    let error = fixture.apply(change).await.unwrap_err();

    assert!(error.message.unwrap().contains("elsewhere"));
    let index = "SELECT name FROM sqlite_schema WHERE type = 'index'";
    assert_eq!(fixture.texts(index), ["i"]);
}

#[tokio::test]
async fn rebuilding_a_parent_keeps_its_children_and_its_counter() {
    let fixture = Fixture::new(SHOP).await;
    let mut change = fixture.change("shop").await;
    column(&mut change.draft, "code").type_name = "VARCHAR(20)".to_owned();
    let preview = fixture.apply(change).await.unwrap();

    assert!(
        preview
            .statements
            .iter()
            .any(|s| s.starts_with("DROP TABLE"))
    );
    assert_eq!(
        fixture.texts("SELECT quote(count(*)) FROM \"order\""),
        ["2"]
    );
    let child = fixture.structure("order").await;
    assert_eq!(child.foreign_keys[0].referenced_table, "shop");
    let inserted = fixture.insert("shop", values([("code", text("c"))])).await;
    assert_eq!(inserted.unwrap(), Some(key(&[("id", "8")])));
    assert_eq!(
        fixture.structure("shop").await.columns[1]
            .collation
            .as_deref(),
        Some("NOCASE")
    );
}

#[tokio::test]
async fn keeps_rowids_and_table_options_while_rebuilding() {
    let fixture = Fixture::new(
        "CREATE TABLE r (a INT, b TEXT); INSERT INTO r (rowid, a, b) VALUES (4, 1, 'x'), (8, 2, 'y');
        CREATE TABLE w (k TEXT PRIMARY KEY, v INT) STRICT, WITHOUT ROWID;
        INSERT INTO w VALUES ('a', 1);",
    )
    .await;
    let mut change = fixture.change("r").await;
    change.draft.columns.remove(0);
    let preview = fixture.apply(change).await.unwrap();
    assert!(preview.destructive);
    assert_eq!(fixture.texts("SELECT rowid || b FROM r"), ["4x", "8y"]);

    let mut change = fixture.change("w").await;
    column(&mut change.draft, "v").type_name = "TEXT".to_owned();
    fixture.apply(change).await.unwrap();
    let options = "SELECT quote(wr) || quote(strict) FROM pragma_table_list('w')";
    assert_eq!(fixture.texts(options), ["11"]);
    assert_eq!(fixture.texts("SELECT typeof(v) FROM w"), ["text"]);
}

#[tokio::test]
async fn rebuilds_and_renames_a_table_that_references_itself() {
    let fixture = Fixture::new(
        "CREATE TABLE tree (id INTEGER PRIMARY KEY, up INT REFERENCES tree, size INT);
        CREATE TABLE leaf (tree_id INT REFERENCES tree(id));
        INSERT INTO tree VALUES (1, NULL, 5), (2, 1, 6);
        INSERT INTO leaf VALUES (2);
        CREATE TRIGGER sized AFTER INSERT ON tree BEGIN
            UPDATE tree SET size = 1 WHERE id = NEW.id;
        END;",
    )
    .await;
    let mut change = fixture.change("tree").await;
    change.draft.name = "wood".to_owned();
    column(&mut change.draft, "id").name = "key".to_owned();
    column(&mut change.draft, "size").type_name = "TEXT".to_owned();
    change.draft.indexes[0].columns = vec!["key".to_owned()];
    fixture.apply(change).await.unwrap();

    let own = fixture.structure("wood").await;
    assert_eq!(own.foreign_keys[0].referenced_table, "wood");
    assert_eq!(own.foreign_keys[0].referenced_columns, ["key"]);
    let leaf = fixture.structure("leaf").await;
    assert_eq!(leaf.foreign_keys[0].referenced_table, "wood");
    assert_eq!(leaf.foreign_keys[0].referenced_columns, ["key"]);
    fixture
        .insert("wood", values([("up", text("2"))]))
        .await
        .unwrap();
    let rows = "SELECT key || typeof(size) || size FROM wood";
    assert_eq!(fixture.texts(rows), ["1text5", "2text6", "3text1"]);
}

#[tokio::test]
async fn says_when_a_new_type_can_change_values() {
    let fixture = Fixture::new("CREATE TABLE t (words TEXT, n INT)").await;
    for (name, type_name, destructive) in [
        ("words", "VARCHAR(5)", false),
        ("words", "INTEGER", true),
        ("n", "TEXT", false),
        ("n", "BIGINT", false),
    ] {
        let mut change = fixture.change("t").await;
        column(&mut change.draft, name).type_name = type_name.to_owned();
        let preview = fixture.preview(&change).await.unwrap();
        assert_eq!(preview.destructive, destructive, "{name} {type_name}");
    }
}

#[tokio::test]
async fn changes_keys_and_indexes() {
    let fixture = Fixture::new(
        "CREATE TABLE p (id INTEGER PRIMARY KEY); INSERT INTO p VALUES (1);
        CREATE TABLE c (a INT, b INT, d TEXT); INSERT INTO c VALUES (1, 1, 'x'), (2, 5, 'y');
        CREATE INDEX c_b ON c (b);",
    )
    .await;
    let mut change = fixture.change("c").await;
    change.draft.indexes[0].name = Some("by b".to_owned());
    change.draft.indexes.push(new_index(&["a"], true, true));
    change
        .draft
        .indexes
        .push(new_index(&["d", "b"], false, false));
    fixture.apply(change).await.unwrap();
    let structure = fixture.structure("c").await;
    let names: Vec<_> = structure
        .indexes
        .iter()
        .map(|index| index.name.as_str())
        .collect();
    assert_eq!(names, ["c_pkey", "by b", "c_d_b_idx"]);
    assert!(!structure.columns[0].column.nullable);

    let mut change = fixture.change("c").await;
    change.draft.foreign_keys.push(ForeignKeyDraft {
        original_name: None,
        name: Some("to_p".to_owned()),
        columns: vec!["b".to_owned()],
        referenced_schema: "-".to_owned(),
        referenced_table: "p".to_owned(),
        referenced_columns: vec!["id".to_owned()],
        on_update: "NO ACTION".to_owned(),
        on_delete: "CASCADE".to_owned(),
    });
    let error = fixture.apply(change.clone()).await.unwrap_err();
    let message = error.message.unwrap();
    assert!(
        message.contains("would no longer match a foreign key"),
        "{message}"
    );
    assert_eq!(fixture.structure("c").await.foreign_keys, []);
    fixture.run("INSERT INTO p VALUES (5)");
    fixture.apply(change).await.unwrap();
    assert_eq!(fixture.structure("c").await.foreign_keys[0].name, "to_p");

    let mut change = fixture.change("c").await;
    change.draft.foreign_keys.clear();
    change.draft.indexes.clear();
    fixture.apply(change).await.unwrap();
    let structure = fixture.structure("c").await;
    assert_eq!(
        (structure.foreign_keys.len(), structure.indexes.len()),
        (0, 0)
    );
}

#[tokio::test]
async fn refuses_changes_that_break_or_lose_something() {
    let fixture = Fixture::new(SHOP).await;
    let refusal = async |change: TableChange| fixture.preview(&change).await.unwrap_err();

    let mut change = fixture.change("order").await;
    change
        .draft
        .columns
        .retain(|column| column.name != "total" && column.name != "doubled");
    change
        .draft
        .indexes
        .retain(|index| index.name.as_deref() != Some("order_big"));
    let message = refusal(change).await.message.unwrap();
    assert!(message.contains("total"), "{message}");

    let mut change = fixture.change("order").await;
    let mut indexes = change.draft.indexes.iter_mut();
    let index = indexes.find(|index| index.columns == ["total"]).unwrap();
    index.columns.push("note".to_owned());
    let message = refusal(change).await.message.unwrap();
    assert!(message.contains("options that would be lost"), "{message}");

    let mut change = fixture.change("order").await;
    column(&mut change.draft, "note").comment = Some("no".to_owned());
    let message = refusal(change).await.message.unwrap();
    assert!(message.contains("cannot store comments"), "{message}");

    let mut change = fixture.change("order").await;
    change
        .draft
        .columns
        .push(new_column("bad", "INT); DROP TABLE shop; --"));
    assert_eq!(refusal(change).await.code, ErrorCode::QueryFailed);

    let mut change = fixture.change("order").await;
    change.draft.columns[0].original_name = Some("gone".to_owned());
    assert_eq!(refusal(change).await.code, ErrorCode::TableChanged);

    let mut change = fixture.change("order").await;
    change.draft.name = "SHOP".to_owned();
    assert_eq!(refusal(change).await.code, ErrorCode::TableExists);

    let change = fixture.change("notes").await;
    let message = refusal(change).await.message.unwrap();
    assert!(message.contains("cannot be changed here"), "{message}");

    let mut change = fixture.change("order").await;
    change.table = Some("none".to_owned());
    assert_eq!(refusal(change).await.code, ErrorCode::TableNotFound);
}

#[tokio::test]
async fn does_not_apply_what_was_not_approved() {
    let fixture = Fixture::new(SHOP).await;
    let mut change = fixture.change("shop").await;
    column(&mut change.draft, "code").type_name = "VARCHAR(20)".to_owned();
    let expected_statements = fixture.preview(&change).await.unwrap().statements;
    fixture.run("CREATE INDEX added_later ON shop (code)");
    let approved = ApprovedTableChange {
        change,
        expected_statements,
    };
    let applied = fixture
        .driver
        .apply_table_change("main", "-", &approved)
        .await;

    assert_eq!(applied.unwrap_err().code, ErrorCode::TableChanged);
}

#[tokio::test]
async fn existing_mismatches_do_not_block_a_change() {
    let fixture = Fixture::new(SHOP).await;
    fixture
        .run("PRAGMA foreign_keys = OFF; INSERT INTO \"order\" (shop_id, note) VALUES (99, 'z');");
    let mut change = fixture.change("order").await;
    column(&mut change.draft, "note").type_name = "VARCHAR(9)".to_owned();

    fixture.apply(change).await.unwrap();

    assert_eq!(
        fixture.texts("SELECT quote(count(*)) FROM \"order\""),
        ["3"]
    );
}

#[tokio::test]
async fn has_no_schemas_to_manage() {
    let fixture = Fixture::new("CREATE TABLE t (a)").await;
    let request = TableMove {
        tables: vec!["t".to_owned()],
        to_schema: "other".to_owned(),
    };
    let driver = &fixture.driver;

    for result in [
        driver.create_schema("main", "other").await,
        driver.drop_schema("main", "-", true).await,
        driver.move_tables("main", "-", &request).await,
    ] {
        assert_eq!(result.unwrap_err().code, ErrorCode::Unsupported);
    }
    let types = driver.column_types("main").await.unwrap();
    assert!(
        types
            .groups
            .iter()
            .any(|group| group.types.contains(&"INTEGER".to_owned()))
    );
}
