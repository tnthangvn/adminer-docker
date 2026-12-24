use std::time::{Duration, Instant};

use ig_core::{
    ActionKind, Cell, CellInput, ColumnKind, ErrorCode, Filter, FilterOp, RowKey, RowSearch,
    RowUpdate, RowValues, Sort, TableAction, TableKind,
};

use crate::support::{Fixture, NOT_UNDONE, is_mariadb, message, quote};

const HOSTILE: &str = "'; DROP TABLE victim; -- \" ` \\ ? :a %_";

pub fn everything() -> RowSearch {
    RowSearch {
        filters: Vec::new(),
        sorts: Vec::new(),
        columns: None,
        limit: 100,
        offset: 0,
        text_limit: 200,
    }
}

fn filter(column: Option<&str>, op: FilterOp, value: Option<&str>) -> Filter {
    Filter {
        column: column.map(str::to_owned),
        op,
        value: value.map(str::to_owned),
    }
}

fn filtered(column: Option<&str>, op: FilterOp, value: Option<&str>) -> RowSearch {
    RowSearch {
        filters: vec![filter(column, op, value)],
        ..everything()
    }
}

fn key(parts: &[(&str, &str)]) -> RowKey {
    let parts = parts.iter();
    RowKey(
        parts
            .map(|&(name, text)| (name.to_owned(), Some(text.to_owned())))
            .collect(),
    )
}

fn value(text: &str) -> CellInput {
    CellInput::Value {
        text: text.to_owned(),
    }
}

fn expression(sql: &str) -> CellInput {
    CellInput::Expression {
        sql: sql.to_owned(),
    }
}

fn values<const N: usize>(values: [(&str, CellInput); N]) -> RowValues {
    values
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect()
}

fn change<const N: usize>(keys: Vec<RowKey>, changes: [(&str, CellInput); N]) -> RowUpdate {
    RowUpdate {
        keys,
        values: values(changes),
        original: None,
    }
}

fn cell(text: &str) -> Option<Cell> {
    Some(Cell {
        text: text.to_owned(),
        truncated: false,
    })
}

impl Fixture {
    async fn first_column(&self, table: &str, search: &RowSearch) -> Vec<String> {
        let page = self.driver.search_rows(self.table(table), search).await;
        let page = page.unwrap_or_else(|error| panic!("{search:?}: {error:?}"));
        let rows = page.rows.into_iter();
        rows.map(|mut row| row.swap_remove(0).unwrap().text)
            .collect()
    }

    async fn texts(&self, table: &str, row: &RowKey) -> Vec<Option<String>> {
        let cells = self.driver.get_row(self.table(table), row).await.unwrap();
        let cells = cells.cells.into_iter();
        cells.map(|cell| cell.map(|cell| cell.text)).collect()
    }

    async fn update(&self, table: &str, update: &RowUpdate) -> Result<u64, ig_core::AppError> {
        let result = self.driver.update_rows(self.table(table), update).await;
        result.map(|result| result.affected)
    }

    async fn delete(&self, table: &str, keys: &[RowKey]) -> Result<u64, ig_core::AppError> {
        let result = self.driver.delete_rows(self.table(table), keys).await;
        result.map(|result| result.affected)
    }

    async fn act(&self, action: ActionKind, tables: &[&str], cascade: bool) -> Vec<Option<String>> {
        let action = TableAction {
            action,
            tables: tables.iter().map(|&name| name.to_owned()).collect(),
            cascade,
        };
        let results = self
            .driver
            .run_table_action(&self.database, "-", &action)
            .await
            .unwrap();
        let named: Vec<_> = results.results.iter().map(|r| r.table.as_str()).collect();
        assert_eq!(named, tables);
        results.results.into_iter().map(|r| r.error).collect()
    }
}

#[tokio::test]
async fn describes_columns() {
    let setup = "CREATE TABLE place (code varchar(5) PRIMARY KEY);
        CREATE TABLE sample (
            id bigint unsigned AUTO_INCREMENT PRIMARY KEY, name varchar(20) NOT NULL DEFAULT 'x' COMMENT 'Tên',
            price decimal(10,2), flag tinyint(1), body json, moment datetime(3), day date, raw blob,
            state enum('mới','it''s'), doubled bigint AS (price * 2), place varchar(5), spot point,
            bits bit(4), FOREIGN KEY (place) REFERENCES place (code)
        ) COMMENT 'Mẫu';
        CREATE VIEW sample_view AS SELECT id FROM sample";
    let Some(fixture) = Fixture::new("ig_test_columns", setup).await else {
        return;
    };
    let driver = &fixture.driver;

    let table = driver.columns(fixture.table("sample")).await.unwrap();
    let view = driver.columns(fixture.table("sample_view")).await.unwrap();

    assert_eq!(table.kind, TableKind::Table);
    assert_eq!(table.comment.as_deref(), Some("Mẫu"));
    assert_eq!(table.row_key, ["id"]);
    let kinds: Vec<_> = table
        .columns
        .iter()
        .map(|column| (column.name.as_str(), column.type_name.as_str(), column.kind))
        .collect();
    let json = kinds[4].1;
    assert_eq!(
        kinds,
        [
            ("id", "bigint unsigned", ColumnKind::Number),
            ("name", "varchar(20)", ColumnKind::Text),
            ("price", "decimal(10,2)", ColumnKind::Number),
            ("flag", "tinyint(1)", ColumnKind::Boolean),
            ("body", json, ColumnKind::Json),
            ("moment", "datetime(3)", ColumnKind::Timestamp),
            ("day", "date", ColumnKind::Date),
            ("raw", "blob", ColumnKind::Binary),
            ("state", "enum('mới','it''s')", ColumnKind::Enum),
            ("doubled", "bigint", ColumnKind::Number),
            ("place", "varchar(5)", ColumnKind::Text),
            ("spot", "point", ColumnKind::Other),
            ("bits", "bit(4)", ColumnKind::Other),
        ]
        .map(|(name, type_name, kind)| (
            name,
            if is_mariadb() && type_name == "bigint unsigned" {
                kinds[0].1
            } else if is_mariadb() && type_name == "bigint" {
                kinds[9].1
            } else {
                type_name
            },
            kind
        ))
    );
    let columns = &table.columns;
    assert!(columns[0].primary_key && columns[0].has_default);
    assert!(columns[1].has_default && !columns[1].nullable);
    assert_eq!(columns[1].comment.as_deref(), Some("Tên"));
    assert!(!columns[2].has_default && columns[2].nullable);
    let expected = ["mới".to_owned(), "it's".to_owned()];
    assert_eq!(columns[8].enum_values.as_deref(), Some(&expected[..]));
    assert!(columns[9].generated);
    let reference = columns[10].references.as_ref().unwrap();
    assert_eq!(
        (
            reference.schema.as_str(),
            reference.table.as_str(),
            reference.column.as_str()
        ),
        ("-", "place", "code")
    );
    assert_eq!((view.kind, view.row_key), (TableKind::View, vec![]));
    let missing = driver.columns(fixture.table("missing")).await.unwrap_err();
    assert_eq!(missing.code, ErrorCode::TableNotFound);
    fixture.drop().await;
}

#[tokio::test]
async fn chooses_the_row_key() {
    let setup = "CREATE TABLE both_keys (a int PRIMARY KEY, b int NOT NULL UNIQUE);
        CREATE TABLE short (a int NOT NULL, b int NOT NULL, c int NOT NULL, UNIQUE wide (a, b), UNIQUE thin (c));
        CREATE TABLE nullable (a int UNIQUE);
        CREATE TABLE prefix (a varchar(50) NOT NULL, KEY (a(3)));
        CREATE TABLE pair (b int, a int, PRIMARY KEY (b, a))";
    let Some(fixture) = Fixture::new("ig_test_keys", setup).await else {
        return;
    };
    let cases: [(&str, &[&str]); 5] = [
        ("both_keys", &["a"]),
        ("short", &["c"]),
        ("nullable", &[]),
        ("prefix", &[]),
        ("pair", &["b", "a"]),
    ];

    for (table, expected) in cases {
        let columns = fixture.driver.columns(fixture.table(table)).await.unwrap();
        assert_eq!(columns.row_key, expected, "{table}");
    }
    fixture.drop().await;
}

#[tokio::test]
async fn filters_every_kind_of_column() {
    let setup = r#"SET SESSION sql_mode = '';
        CREATE TABLE sample (
            id int PRIMARY KEY, name varchar(50), amount decimal(10,2), day date, flag tinyint(1),
            body json, feeling enum('sad','ok','happy'), spot point, code char(4) COLLATE utf8mb4_bin,
            raw varbinary(10), moment datetime, big bigint unsigned, bits bit(4), ratio float,
            old varchar(20) CHARACTER SET latin1, tags set('x','y'), made year, hour time
        );
        INSERT INTO sample VALUES
            (1, 'Táo', 9.50, '2026-01-09', 1, '{"a": 1}', 'sad', POINT(1, 2), 'ab', x'01ff',
                '2026-01-09 00:00:00', 18446744073709551615, b'0101', 0.1, 'café', 'x,y', 2026, '10:00:00'),
            (2, 'táo tàu', 10, '2026-01-10', 0, '[1, 2]', 'ok', POINT(3, 4), 'abc', x'02',
                '2026-01-10 00:00:00', 9223372036854775808, b'0001', 1.5, 'cafe', 'x', 2027, '-10:00:00'),
            (3, '', 100, '0000-00-00', 5, 'null', 'happy', POINT(5, 6), 'B', x'',
                '0000-00-00 00:00:00', 0, b'0000', 1e10, '', '', 0, '00:00:00');
        INSERT INTO sample (id) VALUES (4)"#;
    let Some(mut fixture) = Fixture::new("ig_test_filters", setup).await else {
        return;
    };
    use FilterOp::*;
    let cases: &[(&str, FilterOp, &str, &str)] = &[
        ("id", Eq, "2", "2"),
        ("id", Eq, " 2 ", "2"),
        ("id", In, "1, 3,9", "1 3"),
        ("id", StartsWith, "1", "1"),
        ("name", Eq, "Táo", "1"),
        ("name", Eq, "", "3"),
        ("name", Ne, "", "1 2"),
        ("name", Contains, "TÀU", "2"),
        ("name", Contains, "tao", ""),
        ("name", StartsWith, "táo", "1 2"),
        ("name", In, r#""", Táo"#, "1 3"),
        ("amount", Eq, "9.5", "1"),
        ("amount", Eq, "9.500000000000001", ""),
        ("amount", Gt, "9.5", "2 3"),
        ("amount", Ge, "10", "2 3"),
        ("amount", Lt, "10", "1"),
        ("amount", Le, "10", "1 2"),
        ("amount", Contains, ".5", "1"),
        ("day", Eq, "2026-01-10", "2"),
        ("day", Gt, "2026-01-09", "2"),
        ("day", StartsWith, "2026-01", "1 2"),
        ("day", Eq, "0000-00-00", "3"),
        ("moment", Le, "2026-01-10 00:00:00", "1 2 3"),
        ("moment", Contains, "0000", "3"),
        ("flag", Eq, "true", "1"),
        ("flag", Eq, "5", "3"),
        ("flag", Ne, "true", "2 3"),
        ("flag", In, "false", "2"),
        ("body", Eq, r#"{"a": 1}"#, "1"),
        ("body", Contains, r#""a": 1"#, "1"),
        ("feeling", Eq, "ok", "2"),
        ("feeling", In, "sad,happy", "1 3"),
        ("feeling", Contains, "A", "1 3"),
        ("spot", Eq, "POINT(3 4)", "2"),
        ("code", Eq, "ab", "1"),
        ("code", Eq, "b", ""),
        ("code", Contains, "b", "1 2 3"),
        ("raw", Eq, "0x02", "2"),
        ("raw", Eq, "0x", "3"),
        ("raw", StartsWith, "0x01", "1"),
        ("big", Eq, "18446744073709551615", "1"),
        ("big", Gt, "9223372036854775807", "1 2"),
        ("bits", Eq, "0101", "1"),
        ("bits", Contains, "01", "1 2"),
        ("ratio", Eq, "0.1", "1"),
        ("ratio", Gt, "1", "2 3"),
        ("old", Eq, "café", "1 2"),
        ("old", Eq, "đ", ""),
        ("old", Contains, "FÉ", "1"),
        ("tags", Eq, "x,y", "1"),
        ("made", Eq, "2026", "1"),
        ("hour", Lt, "00:00:00", "2"),
        ("id", NotIn, "1, 3,9", "2 4"),
        ("name", NotIn, r#""", Táo"#, "2"),
        ("name", NotContains, "TÁO", "3"),
        ("amount", NotContains, ".5", "2 3"),
        ("tags", NotContains, "Y", "2 3"),
        ("feeling", NotIn, "sad,happy", "2"),
        ("name", Matches, "o$", "1"),
        ("name", Matches, "t[aà]u$", "2"),
        ("name", NotMatches, "o$", "2 3"),
        ("id", Matches, "^[13]$", "1 3"),
        ("day", Matches, "^[0-9]{4}-01", "1 2"),
        ("raw", Matches, "FF$", "1"),
        ("code", Matches, "^b", ""),
        ("code", Matches, "^B", "3"),
        ("old", Matches, "é$", "1"),
        ("bits", NotMatches, "1$", "3"),
    ];

    for &(column, op, text, expected) in cases {
        let search = filtered(Some(column), op, Some(text));
        let page = fixture
            .driver
            .search_rows(fixture.table("sample"), &search)
            .await;
        let page = page.unwrap_or_else(|error| panic!("{column} {op:?} {text}: {error:?}"));
        let ids: Vec<_> = page
            .rows
            .iter()
            .map(|r| r[0].clone().unwrap().text)
            .collect();
        assert_eq!(
            ids.join(" "),
            expected,
            "{column} {op:?} {text}: {}",
            page.sql
        );
        let written: Vec<mysql_async::Row> =
            mysql_async::prelude::Queryable::query(&mut fixture.admin, &page.sql)
                .await
                .unwrap_or_else(|error| panic!("{}: {error}", page.sql));
        assert_eq!(written.len(), ids.len(), "{}", page.sql);
        let counted = fixture
            .driver
            .count_rows(fixture.table("sample"), &search.filters)
            .await;
        assert_eq!(counted.unwrap().count, ids.len() as i64);
    }

    let columns = fixture.driver.columns(fixture.table("sample")).await;
    for column in &columns.unwrap().columns[1..] {
        let name = Some(column.name.as_str());
        let search = filtered(name, IsNull, None);
        assert_eq!(fixture.first_column("sample", &search).await, ["4"]);
        let search = filtered(name, IsNotNull, None);
        let ids = fixture.first_column("sample", &search).await;
        assert_eq!(ids, ["1", "2", "3"], "{name:?}");
    }

    let anywhere: &[(FilterOp, Option<&str>, &str)] = &[
        (Contains, Some("táo"), "1 2"),
        (Contains, Some("2026-01-10"), "2"),
        (Eq, Some("happy"), "3"),
        (In, Some("sad, ok"), "1 2"),
        (IsNull, None, "4"),
        (IsNotNull, None, "1 2 3"),
        (NotContains, Some("táo"), "3"),
        (NotIn, Some("sad, ok"), "3"),
        (Matches, Some("^(sad|happy)$"), "1 3"),
        (NotMatches, Some("^(sad|happy)$"), "2"),
    ];
    for &(op, text, expected) in anywhere {
        let ids = fixture
            .first_column("sample", &filtered(None, op, text))
            .await;
        assert_eq!(ids.join(" "), expected, "any column {op:?} {text:?}");
    }

    for (column, text) in [
        ("id", "abc"),
        ("id", "1.5"),
        ("big", "-1"),
        ("amount", "1x"),
    ] {
        let wrong = filtered(Some(column), Eq, Some(text));
        let error = fixture
            .driver
            .search_rows(fixture.table("sample"), &wrong)
            .await;
        assert!(message(error.unwrap_err()).contains(text));
    }
    let unknown = filtered(Some("nothing"), Eq, Some("1"));
    let error = fixture
        .driver
        .search_rows(fixture.table("sample"), &unknown)
        .await;
    assert_eq!(message(error.unwrap_err()), "Unknown column 'nothing'");
    for op in [Eq, Contains, In] {
        let without_value = filtered(Some("id"), op, None);
        let error = fixture
            .driver
            .search_rows(fixture.table("sample"), &without_value)
            .await;
        assert_eq!(error.unwrap_err().code, ErrorCode::RequestInvalid);
    }
    fixture.drop().await;
}

#[tokio::test]
async fn finds_pattern_characters_as_they_are() {
    let setup = r"CREATE TABLE sample (note varchar(50) PRIMARY KEY);
        INSERT INTO sample VALUES ('100%'), ('100 percent'), ('a_b'), ('axb'), ('c:\\dir'), ('it''s'), ('a!b')";
    let Some(fixture) = Fixture::new("ig_test_patterns", setup).await else {
        return;
    };
    let cases = [
        ("0%", "100%"),
        ("%", "100%"),
        ("a_", "a_b"),
        ("_", "a_b"),
        (r"\", r"c:\dir"),
        ("t'", "it's"),
        ("!", "a!b"),
    ];

    for (text, expected) in cases {
        let search = filtered(Some("note"), FilterOp::Contains, Some(text));
        assert_eq!(
            fixture.first_column("sample", &search).await,
            [expected],
            "{text}"
        );
        let driver = &fixture.driver;
        let found = driver
            .find_text(&fixture.database, "-", text, 10)
            .await
            .unwrap();
        assert_eq!(found.matches.len(), 1, "{text}");
        assert_eq!(found.matches[0].count, 1, "{text}");
    }
    fixture.drop().await;
}

#[tokio::test]
async fn treats_every_input_as_data() {
    let name = quote(HOSTILE);
    let setup = format!(
        "CREATE TABLE victim (id int PRIMARY KEY); INSERT INTO victim VALUES (1);
        CREATE TABLE {name} (id int AUTO_INCREMENT PRIMARY KEY, {name} varchar(100))"
    );
    let Some(mut fixture) = Fixture::new("ig_test_hostile", &setup).await else {
        return;
    };
    let table = fixture.table(HOSTILE);
    let driver = &fixture.driver;

    let row = values([(HOSTILE, value(HOSTILE))]);
    let inserted = driver.insert_row(table, &row).await.unwrap().key.unwrap();
    let texts = fixture.texts(HOSTILE, &inserted).await;
    assert_eq!(texts[1].as_deref(), Some(HOSTILE));
    for op in [FilterOp::Eq, FilterOp::Contains, FilterOp::StartsWith] {
        let search = RowSearch {
            sorts: vec![Sort {
                column: HOSTILE.to_owned(),
                descending: true,
            }],
            ..filtered(Some(HOSTILE), op, Some(HOSTILE))
        };
        assert_eq!(fixture.first_column(HOSTILE, &search).await, ["1"]);
    }
    let listed = format!("\"{}\"", HOSTILE.replace('"', "\"\""));
    let search = filtered(Some(HOSTILE), FilterOp::In, Some(&listed));
    assert_eq!(fixture.first_column(HOSTILE, &search).await, ["1"]);
    let update = change(vec![inserted.clone()], [(HOSTILE, value("x' OR '1'='1"))]);
    assert_eq!(fixture.update(HOSTILE, &update).await.unwrap(), 1);
    let found = driver
        .find_text(&fixture.database, "-", "' OR '", 10)
        .await
        .unwrap();
    assert_eq!(found.matches[0].table, HOSTILE);
    let deleted = driver.delete_rows(table, &[inserted]).await.unwrap();
    assert_eq!(deleted.affected, 1);
    assert_eq!(fixture.single("SELECT count(*) FROM victim").await, "1");
    fixture.drop().await;
}

#[tokio::test]
async fn reads_and_writes_values_exactly() {
    let setup = "SET SESSION sql_mode = '';
        CREATE TABLE sample (
            id int PRIMARY KEY, big bigint unsigned, small bigint, exact decimal(65,30), ratio double,
            single float, bits bit(12), flag tinyint(1), day date, moment timestamp(6) NULL, duration time(3),
            made year, name varchar(20), raw blob, body json, spot geometry, state enum('it''s','b')
        );
        INSERT INTO sample (id, day, moment, flag, state)
            VALUES (9, '0000-00-00', '0000-00-00 00:00:00', 7, '')";
    let Some(mut fixture) = Fixture::new("ig_test_exact", setup).await else {
        return;
    };
    let exact = "12345678901234567890123456789012345.123456789012345678901234567890";
    let texts = [
        ("id", "1"),
        ("big", "18446744073709551615"),
        ("small", "-9223372036854775808"),
        ("exact", exact),
        ("ratio", "0.1"),
        ("single", "0.1"),
        ("bits", "000000000101"),
        ("flag", "true"),
        ("day", "2026-12-24"),
        ("moment", "2026-12-24 01:02:03.456789"),
        ("duration", "-838:59:58.999"),
        ("made", "2026"),
        ("name", "🍏 é 'x' \\ \"y\""),
        ("raw", "0x00FF27"),
        ("body", r#"{"a": [1, "ế"]}"#),
        ("spot", "SRID=4326;POINT(10 20)"),
        ("state", "it's"),
    ];
    let row = texts
        .iter()
        .map(|(name, text)| ((*name).to_owned(), value(text)))
        .collect();
    let table = fixture.table("sample");

    let inserted = fixture.driver.insert_row(table, &row).await.unwrap();
    let id = inserted.key.unwrap();
    let cells = fixture.texts("sample", &id).await;

    for ((name, expected), text) in texts.iter().zip(&cells) {
        assert_eq!(text.as_deref(), Some(*expected), "{name}");
    }
    let original = texts
        .iter()
        .map(|(name, text)| ((*name).to_owned(), Some((*text).to_owned())))
        .collect();
    let update = RowUpdate {
        original: Some(original),
        keys: vec![id.clone()],
        values: row,
    };
    assert_eq!(fixture.update("sample", &update).await.unwrap(), 1);
    for (name, text) in texts {
        let search = filtered(Some(name), FilterOp::Eq, Some(text));
        let ids = fixture.first_column("sample", &search).await;
        assert_eq!(ids, ["1"], "{name}");
    }

    let zero = fixture.texts("sample", &key(&[("id", "9")])).await;
    assert_eq!(zero[7].as_deref(), Some("7"));
    assert_eq!(zero[8].as_deref(), Some("0000-00-00"));
    assert_eq!(zero[9].as_deref(), Some("0000-00-00 00:00:00.000000"));
    assert_eq!(zero[16].as_deref(), Some(""));
    let stored = fixture.single("SELECT hex(raw) FROM sample WHERE id = 1");
    assert_eq!(stored.await, "00FF27");
    fixture.drop().await;
}

#[tokio::test]
async fn never_receives_more_than_the_text_limit() {
    let setup = "CREATE TABLE sample (id int PRIMARY KEY, note longtext, raw longblob);
        INSERT INTO sample VALUES (1, repeat('ế', 1000000), repeat('a', 1000000)), (2, 'ngắn', 'ab')";
    let Some(fixture) = Fixture::new("ig_test_long", setup).await else {
        return;
    };
    let search = RowSearch {
        text_limit: 5,
        ..everything()
    };

    let page = fixture
        .driver
        .search_rows(fixture.table("sample"), &search)
        .await
        .unwrap();

    let cut = |text: &str| {
        Some(Cell {
            text: text.to_owned(),
            truncated: true,
        })
    };
    assert_eq!(page.rows[0][1..], [cut("ếếếếế"), cut("0x616")]);
    assert_eq!(page.rows[1][1..], [cell("ngắn"), cut("0x616")]);
    fixture.drop().await;
}

#[tokio::test]
async fn pages_through_rows_in_a_stable_order() {
    let setup = "CREATE TABLE sample (id int PRIMARY KEY, parity int, note varchar(10));
        INSERT INTO sample WITH RECURSIVE n AS (SELECT 1 AS i UNION ALL SELECT i + 1 FROM n WHERE i < 250)
            SELECT i, i % 2, if(i = 7, NULL, 'x') FROM n;
        CREATE TABLE keyless (note varchar(10)); INSERT INTO keyless VALUES ('a'), ('a')";
    let Some(fixture) = Fixture::new("ig_test_pages", setup).await else {
        return;
    };
    let mut search = RowSearch {
        sorts: vec![Sort {
            column: "parity".to_owned(),
            descending: true,
        }],
        ..everything()
    };
    let mut seen = Vec::new();
    loop {
        let page = fixture
            .driver
            .search_rows(fixture.table("sample"), &search)
            .await
            .unwrap();
        assert_eq!(page.keys.unwrap().len(), page.rows.len());
        let ids = page.rows.iter().map(|row| row[0].clone().unwrap().text);
        seen.extend(ids.map(|id| id.parse::<u32>().unwrap()));
        if !page.has_more {
            break;
        }
        search.offset += 100;
    }
    let odd = (1..=250).step_by(2);
    let expected: Vec<u32> = odd.chain((2..=250).step_by(2)).collect();
    assert_eq!(seen, expected);

    let page = fixture
        .driver
        .search_rows(fixture.table("keyless"), &everything())
        .await
        .unwrap();
    assert_eq!((page.rows.len(), page.keys), (2, None));
    fixture.drop().await;
}

#[tokio::test]
async fn inserts_rows() {
    let setup =
        "CREATE TABLE sample (id int AUTO_INCREMENT PRIMARY KEY, note varchar(20) DEFAULT 'none',
            code varchar(3), stamp date, doubled int AS (id * 2) VIRTUAL);
        CREATE TABLE named (code varchar(10) PRIMARY KEY, day date);
        CREATE TABLE pair (a int, b datetime, PRIMARY KEY (a, b));
        CREATE TABLE random (id varchar(36) DEFAULT (uuid()) PRIMARY KEY, note int);
        CREATE TABLE keyless (note varchar(20));
        CREATE VIEW notes AS SELECT note FROM keyless;
        CREATE VIEW total AS SELECT count(*) AS total FROM keyless";
    let setup = setup.replace("(id * 2) VIRTUAL", "(length(code) * 2) VIRTUAL");
    let Some(mut fixture) = Fixture::new("ig_test_insert", &setup).await else {
        return;
    };
    let driver = fixture.driver.clone();
    let table = fixture.table("sample");

    let new = values([
        ("note", value("")),
        ("code", CellInput::Null),
        ("stamp", expression("current_date -- today")),
    ]);
    let first = driver.insert_row(table, &new).await.unwrap().key.unwrap();
    let defaults = values([("note", CellInput::Default), ("id", CellInput::Default)]);
    let second = driver.insert_row(table, &defaults).await.unwrap();
    let third = driver.insert_row(table, &values([])).await.unwrap();

    assert_eq!(first, key(&[("id", "1")]));
    let cells = driver.get_row(table, &first).await.unwrap().cells;
    assert_eq!(cells[1..3], [cell(""), None]);
    assert!(cells[3].is_some());
    for (key, id) in [(second.key.unwrap(), "2"), (third.key.unwrap(), "3")] {
        let cells = driver.get_row(table, &key).await.unwrap().cells;
        assert_eq!(cells[..2], [cell(id), cell("none")]);
    }

    let named = values([("code", value("Ab")), ("day", value("2026-1-2"))]);
    let inserted = driver.insert_row(fixture.table("named"), &named).await;
    assert_eq!(inserted.unwrap().key, Some(key(&[("code", "Ab")])));
    let pair = values([("a", value("7")), ("b", value("2026-1-2 3:4:5"))]);
    let inserted = driver.insert_row(fixture.table("pair"), &pair).await;
    let expected = key(&[("a", "7"), ("b", "2026-01-02 03:04:05")]);
    assert_eq!(inserted.unwrap().key, Some(expected));
    let random = driver
        .insert_row(fixture.table("random"), &values([("note", value("1"))]))
        .await;
    assert_eq!(random.unwrap().key, None);

    for (column, text, expected) in [
        ("code", "abcd", "Data too long for column 'code'"),
        ("id", "x", "x"),
        ("id", "1", "Duplicate entry '1'"),
        ("stamp", "2026-02-30", "Incorrect date value: '2026-02-30'"),
        ("doubled", "1", "generated column"),
    ] {
        let error = driver
            .insert_row(table, &values([(column, value(text))]))
            .await;
        let message = message(error.unwrap_err());
        assert!(message.contains(expected), "{column} {text}: {message}");
    }
    let injected = expression("1); DROP TABLE sample; --");
    let error = driver
        .insert_row(table, &values([("note", injected)]))
        .await;
    assert!(message(error.unwrap_err()).contains("error in your SQL syntax"));

    let note = values([("note", value("x"))]);
    for name in ["keyless", "notes"] {
        let inserted = driver.insert_row(fixture.table(name), &note).await.unwrap();
        assert_eq!(inserted.key, None);
    }
    let error = driver
        .insert_row(fixture.table("total"), &values([("total", value("1"))]))
        .await;
    assert!(message(error.unwrap_err()).contains("not insertable"));
    assert_eq!(fixture.single("SELECT count(*) FROM keyless").await, "2");
    assert_eq!(fixture.single("SELECT count(*) FROM sample").await, "3");
    fixture.drop().await;
}

#[tokio::test]
async fn updates_rows() {
    let setup = "CREATE TABLE sample (a int, b varchar(10), note varchar(20), amount double, PRIMARY KEY (a, b));
        INSERT INTO sample VALUES (1, 'x', 'one', 0.1), (1, 'y', 'two', 0.2), (2, 'x', NULL, NULL);
        CREATE TABLE keyless (note varchar(10)); INSERT INTO keyless VALUES ('a')";
    let Some(mut fixture) = Fixture::new("ig_test_update", setup).await else {
        return;
    };
    let row = |a: &str, b: &str| key(&[("a", a), ("b", b)]);

    let both = || vec![row("1", "x"), row("1", "y")];
    let update = change(both(), [("note", expression("upper(note)"))]);
    assert_eq!(fixture.update("sample", &update).await.unwrap(), 2);
    let shouted = "SELECT count(*) FROM sample WHERE binary note IN ('ONE', 'TWO')";
    assert_eq!(fixture.single(shouted).await, "2");
    assert_eq!(fixture.update("sample", &update).await.unwrap(), 2);

    let twice = vec![row("2", "x"), row("2", "x")];
    let update = change(twice, [("note", value("")), ("a", value("3"))]);
    assert_eq!(fixture.update("sample", &update).await.unwrap(), 1);
    let empty = "SELECT count(*) FROM sample WHERE a = 3 AND note = ''";
    assert_eq!(fixture.single(empty).await, "1");

    let with_missing = vec![row("1", "x"), row("9", "x")];
    let update = change(with_missing, [("note", value("lost"))]);
    let error = fixture.update("sample", &update).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::RowNotFound);
    assert_eq!(fixture.single(shouted).await, "2");

    let note = |keys| change(keys, [("note", value("b"))]);
    let keyless = note(vec![key(&[("note", "a")])]);
    let error = fixture.update("keyless", &keyless).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::RowNoKey);
    for keys in [
        vec![],
        vec![key(&[("a", "1")])],
        vec![key(&[("a", "1"), ("note", "ONE")])],
    ] {
        let error = fixture.update("sample", &note(keys)).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::RequestInvalid);
    }
    let nothing = change(vec![row("1", "x")], []);
    let error = fixture.update("sample", &nothing).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::RequestInvalid);
    fixture.drop().await;
}

#[tokio::test]
async fn refuses_to_overwrite_a_changed_row() {
    let setup =
        "CREATE TABLE sample (id int PRIMARY KEY, note varchar(20), amount float, raw blob);
        INSERT INTO sample VALUES (1, 'one', 0.1, x'01'), (2, NULL, NULL, NULL)";
    let Some(mut fixture) = Fixture::new("ig_test_changed", setup).await else {
        return;
    };
    let edit = |id: &str, note: Option<&str>, amount: Option<&str>, raw: Option<&str>| RowUpdate {
        original: Some(
            [("note", note), ("amount", amount), ("raw", raw)]
                .into_iter()
                .map(|(name, text)| (name.to_owned(), text.map(str::to_owned)))
                .collect(),
        ),
        ..change(vec![key(&[("id", id)])], [("note", value("mine"))])
    };

    for other in ["ONE", "óne", "one ", "one\0"] {
        let looks_equal = edit("1", Some(other), Some("0.1"), Some("0x01"));
        let error = fixture.update("sample", &looks_equal).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::RowChanged, "{other:?}");
    }
    let same = edit("1", Some("one"), Some("0.1"), Some("0x01"));
    assert_eq!(fixture.update("sample", &same).await.unwrap(), 1);
    let stale = fixture.update("sample", &same).await.unwrap_err();
    assert_eq!(stale.code, ErrorCode::RowChanged);
    let empty_is_not_null = edit("2", Some(""), None, None);
    let error = fixture.update("sample", &empty_is_not_null).await;
    assert_eq!(error.unwrap_err().code, ErrorCode::RowChanged);
    let nulls = edit("2", None, None, None);
    assert_eq!(fixture.update("sample", &nulls).await.unwrap(), 1);
    let gone = fixture.update("sample", &edit("9", None, None, None)).await;
    assert_eq!(gone.unwrap_err().code, ErrorCode::RowNotFound);

    fixture
        .run("START TRANSACTION; UPDATE sample SET note = 'theirs' WHERE id = 1")
        .await;
    let mine = edit("1", Some("mine"), Some("0.1"), Some("0x01"));
    let driver = fixture.driver.clone();
    let path = ig_core::TablePath {
        database: "ig_test_changed",
        schema: "-",
        table: "sample",
    };
    let (result, ()) = tokio::join!(driver.update_rows(path, &mine), async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        fixture.run("COMMIT").await;
    });
    assert_eq!(result.unwrap_err().code, ErrorCode::RowChanged);
    let theirs = "SELECT count(*) FROM sample WHERE note = 'theirs'";
    assert_eq!(fixture.single(theirs).await, "1");
    fixture.drop().await;
}

#[tokio::test]
async fn deletes_all_rows_or_none() {
    let setup = "CREATE TABLE sample (id int PRIMARY KEY);
        INSERT INTO sample WITH RECURSIVE n AS (SELECT 1 AS i UNION ALL SELECT i + 1 FROM n WHERE i < 1000)
            SELECT i FROM n;
        CREATE TABLE child (id int, FOREIGN KEY (id) REFERENCES sample (id));
        INSERT INTO child VALUES (1)";
    let Some(mut fixture) = Fixture::new("ig_test_delete", setup).await else {
        return;
    };
    let keys = |ids: std::ops::RangeInclusive<i32>| {
        ids.map(|id| key(&[("id", &id.to_string())]))
            .collect::<Vec<_>>()
    };
    let driver = fixture.driver.clone();
    let table = fixture.table("sample");
    let count = "SELECT count(*) FROM sample";

    let missing = driver.delete_rows(table, &keys(999..=1001)).await;
    assert_eq!(missing.unwrap_err().code, ErrorCode::RowNotFound);
    let referenced = driver.delete_rows(table, &keys(1..=2)).await;
    assert!(message(referenced.unwrap_err()).contains("foreign key constraint"));
    let deleted = driver.delete_rows(table, &keys(2..=1000)).await;
    assert_eq!(deleted.unwrap().affected, 999);
    assert_eq!(fixture.single(count).await, "1");
    fixture.drop().await;
}

#[tokio::test]
async fn tells_similar_text_keys_apart() {
    let not_padded = if is_mariadb() {
        "latin1 COLLATE latin1_nopad_bin"
    } else {
        "utf8mb4 COLLATE utf8mb4_0900_bin"
    };
    let charsets = [
        ("latin", "latin1 COLLATE latin1_general_cs"),
        ("latin_bin", "latin1 COLLATE latin1_bin"),
        ("three", "utf8mb3 COLLATE utf8mb3_bin"),
        ("wide", "utf16 COLLATE utf16_bin"),
        ("full", "utf8mb4 COLLATE utf8mb4_bin"),
        ("not_padded", not_padded),
    ];
    let setup = charsets.map(|(table, charset)| {
        format!(
            "CREATE TABLE {table} (name varchar(20) CHARACTER SET {charset} PRIMARY KEY, note varchar(9))
                ENGINE = {engine};
            INSERT INTO {table} VALUES ('Måns', '1'), ('Mans', '2'), ('mans', '3'), ('måns', '4'),
                ('?', '5'), ('??', '6')",
            engine = if table == "latin_bin" { "MyISAM" } else { "InnoDB" }
        )
    });
    let Some(mut fixture) = Fixture::new("ig_test_similar", &setup.join(";")).await else {
        return;
    };
    fixture
        .run("INSERT INTO not_padded VALUES ('a', '7'), ('a ', '8')")
        .await;
    let row = |name: &str| key(&[("name", name)]);
    let driver = fixture.driver.clone();

    for (table, _) in charsets {
        let notes =
            format!("SELECT group_concat(note ORDER BY note) FROM {table} WHERE note < '7'");
        for (op, value, count) in [
            (FilterOp::Eq, "Måns", 1),
            (FilterOp::Eq, "Mans", 1),
            (FilterOp::In, "Måns, mans", 2),
            (FilterOp::Ne, "Måns", 5),
            (FilterOp::NotIn, "Måns, Mans", 4),
        ] {
            let mut search = filtered(Some("name"), op, Some(value));
            search
                .filters
                .push(filter(Some("note"), FilterOp::Lt, Some("7")));
            let found = fixture.first_column(table, &search).await;
            assert_eq!(found.len(), count, "{table} {op:?} {value}: {found:?}");
        }
        let search = filtered(Some("name"), FilterOp::Eq, Some("Måns"));
        let page = driver.search_rows(fixture.table(table), &search).await;
        let sql = page.unwrap().sql;
        let explain = format!("EXPLAIN FORMAT=JSON {sql}");
        let plan: Option<String> =
            mysql_async::prelude::Queryable::query_first(&mut fixture.admin, explain)
                .await
                .unwrap();
        let plan = plan.unwrap();
        assert!(plan.contains("\"key\": \"PRIMARY\""), "{sql}\n{plan}");

        let texts = fixture.texts(table, &row("Måns")).await;
        assert_eq!(texts[1].as_deref(), Some("1"), "{table}");
        let update = change(vec![row("Måns")], [("note", value("0"))]);
        assert_eq!(fixture.update(table, &update).await, Ok(1), "{table}");
        assert_eq!(fixture.single(&notes).await, "0,2,3,4,5,6", "{table}");
        let deleted = fixture.delete(table, &[row("måns")]).await;
        assert_eq!(deleted, Ok(1), "{table}");
        assert_eq!(fixture.single(&notes).await, "0,2,3,5,6", "{table}");

        let unknown = if table == "three" { "😀" } else { "Ж" };
        let search = |op, value: &str| filtered(Some("name"), op, Some(value));
        let any = everything();
        let all = fixture.first_column(table, &any).await.len();
        for (op, value, count) in [
            (FilterOp::Eq, unknown.to_owned(), 0),
            (FilterOp::Ne, unknown.to_owned(), all),
            (FilterOp::In, format!("{unknown}, Mans"), 1),
            (FilterOp::NotIn, format!("{unknown}, Mans"), all - 1),
        ] {
            let found = fixture.first_column(table, &search(op, &value)).await;
            assert_eq!(found.len(), count, "{table} {op:?} {value}: {found:?}");
        }
        for keys in [vec![row(unknown)], vec![row("Mans"), row(unknown)]] {
            let deleted = fixture.delete(table, &keys).await;
            let code = deleted.unwrap_err().code;
            assert_eq!(code, ErrorCode::RowNotFound, "{table}");
        }
        assert_eq!(fixture.single(&notes).await, "0,2,3,5,6", "{table}");
    }

    assert_eq!(fixture.delete("not_padded", &[row("a ")]).await, Ok(1));
    assert_eq!(fixture.texts("not_padded", &row("a")).await.len(), 2);
    fixture.drop().await;
}

#[tokio::test]
async fn changes_every_row_or_none_without_transactions() {
    let mut engines = vec!["MyISAM", "MEMORY"];
    if is_mariadb() {
        engines.push("Aria");
    }
    let setup = engines.iter().map(|engine| {
        format!(
            "CREATE TABLE `{engine}` (id int PRIMARY KEY, code int UNIQUE) ENGINE = {engine};
            INSERT INTO `{engine}` VALUES (1, 1), (2, 2), (3, 3)"
        )
    });
    let setup = setup.collect::<Vec<_>>().join(";");
    let Some(mut fixture) = Fixture::new("ig_test_engines", &setup).await else {
        return;
    };
    let rows = |ids: &[&str]| ids.iter().map(|id| key(&[("id", id)])).collect::<Vec<_>>();

    for engine in engines {
        let codes = format!("SELECT group_concat(code ORDER BY code) FROM `{engine}`");
        let missing = rows(&["1", "2", "9"]);
        let deleted = fixture.delete(engine, &missing).await;
        assert_eq!(deleted.unwrap_err().code, ErrorCode::RowNotFound);
        assert_eq!(fixture.single(&codes).await, "1,2,3", "{engine}");
        let update = change(missing, [("code", expression("code + 10"))]);
        let updated = fixture.update(engine, &update).await;
        assert_eq!(updated.unwrap_err().code, ErrorCode::RowNotFound);
        assert_eq!(fixture.single(&codes).await, "1,2,3", "{engine}");

        let clash = change(rows(&["1", "2"]), [("code", value("9"))]);
        let error = message(fixture.update(engine, &clash).await.unwrap_err());
        assert!(
            error.starts_with("Duplicate entry '9'") && error.ends_with(NOT_UNDONE),
            "{error}"
        );
        let twice = change(rows(&["3"]), [("code", value("2"))]);
        let error = message(fixture.update(engine, &twice).await.unwrap_err());
        assert!(!error.contains(NOT_UNDONE), "{error}");
        let deleted = fixture.delete(engine, &rows(&["2", "3", "3"])).await;
        assert_eq!(deleted, Ok(2), "{engine}");
    }
    fixture.drop().await;
}

#[tokio::test]
async fn counts_rows_and_estimates_when_it_takes_too_long() {
    let setup = "CREATE TABLE numbers (i int PRIMARY KEY);
        INSERT INTO numbers WITH RECURSIVE n AS (SELECT 1 AS i UNION ALL SELECT i + 1 FROM n WHERE i < 1000)
            SELECT i FROM n;
        CREATE VIEW slow AS SELECT i FROM numbers WHERE sleep(0.05) = 0;
        ANALYZE TABLE numbers";
    let Some(fixture) = Fixture::new("ig_test_count", setup).await else {
        return;
    };
    let driver = &fixture.driver;

    let exact = driver.count_rows(fixture.table("numbers"), &[]).await;
    let exact = exact.unwrap();
    assert_eq!((exact.count, exact.exact), (1000, true));
    let started = Instant::now();
    let slow = driver.count_rows(fixture.table("slow"), &[]).await;
    let elapsed = started.elapsed();
    println!("slow count: {slow:?} after {elapsed:?}");
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    assert!(slow.is_ok_and(|count| !count.exact));
    fixture.drop().await;
}

#[tokio::test]
async fn runs_table_actions() {
    let setup = "CREATE TABLE a (id int PRIMARY KEY, b int);
        CREATE TABLE b (id int PRIMARY KEY, a int, CONSTRAINT b_a FOREIGN KEY (a) REFERENCES a (id));
        ALTER TABLE a ADD CONSTRAINT a_b FOREIGN KEY (b) REFERENCES b (id);
        INSERT INTO a VALUES (1, NULL); INSERT INTO b VALUES (1, 1);
        CREATE TABLE free (id int); INSERT INTO free VALUES (1);
        CREATE VIEW a_view AS SELECT id FROM a";
    let Some(mut fixture) = Fixture::new("ig_test_actions", setup).await else {
        return;
    };
    use ActionKind::*;
    let rows =
        "SELECT (SELECT count(*) FROM a) + (SELECT count(*) FROM b) + (SELECT count(*) FROM free)";
    let tables =
        "SELECT count(*) FROM information_schema.TABLES WHERE TABLE_SCHEMA = 'ig_test_actions'";
    let keys = "SELECT count(*) FROM information_schema.REFERENTIAL_CONSTRAINTS
        WHERE CONSTRAINT_SCHEMA = 'ig_test_actions'";

    assert_eq!(
        fixture.act(Vacuum, &["a", "free"], false).await,
        [None, None]
    );
    let maintained = fixture.act(Analyze, &["a", "a_view"], false).await;
    assert_eq!(maintained[0], None);
    assert!(maintained[1].is_some(), "{maintained:?}");

    for action in [Truncate, Drop] {
        for error in fixture.act(action, &["free", "a"], false).await {
            assert_eq!(
                error.as_deref(),
                Some("Table 'a' is referenced by 'b' (b_a)")
            );
        }
    }
    assert_eq!(fixture.single(rows).await, "3");
    assert_eq!(fixture.act(Truncate, &["a"], true).await, [None]);
    assert_eq!(fixture.single(rows).await, "1");
    let results = fixture
        .act(Truncate, &["free", "a_view", "a", "b"], false)
        .await;
    assert!(results[1].is_some());
    assert_eq!(results[2..], [None, None]);
    assert_eq!(fixture.single(rows).await, "0");
    let orphan = "INSERT INTO b VALUES (1, 99)";
    let refused = mysql_async::prelude::Queryable::query_drop(&mut fixture.admin, orphan).await;
    assert!(refused.is_err());
    let new = values([("id", value("1")), ("a", value("99"))]);
    for _ in 0..3 {
        let inserted = fixture.driver.insert_row(fixture.table("b"), &new).await;
        assert!(message(inserted.unwrap_err()).contains("foreign key constraint"));
    }

    let action = TableAction {
        action: Drop,
        tables: vec!["free".to_owned(), "nothing".to_owned()],
        cascade: false,
    };
    let driver = fixture.driver.clone();
    let missing = driver.run_table_action("ig_test_actions", "-", &action);
    assert_eq!(missing.await.unwrap_err().code, ErrorCode::TableNotFound);
    assert_eq!(fixture.single(tables).await, "4");
    assert_eq!(fixture.single(keys).await, "2");
    assert_eq!(fixture.act(Drop, &["a"], true).await, [None]);
    assert_eq!(fixture.single(tables).await, "3");
    assert_eq!(fixture.single(keys).await, "0");
    let dropped = ["a_view", "b", "free"];
    assert_eq!(fixture.act(Drop, &dropped, false).await, [None, None, None]);
    assert_eq!(fixture.single(tables).await, "0");
    fixture.drop().await;
}

#[tokio::test]
async fn empties_or_drops_no_table_before_those_that_point_to_it() {
    let setup = "CREATE TABLE a (id int PRIMARY KEY);
        CREATE TABLE b (id int PRIMARY KEY, a int, CONSTRAINT b_a FOREIGN KEY (a) REFERENCES a (id));
        CREATE TABLE c (id int PRIMARY KEY, a int, b int, next int,
            CONSTRAINT c_a FOREIGN KEY (a) REFERENCES a (id),
            CONSTRAINT c_b FOREIGN KEY (b) REFERENCES b (id),
            CONSTRAINT c_c FOREIGN KEY (next) REFERENCES c (id));
        CREATE TABLE free (id int);
        INSERT INTO a VALUES (1); INSERT INTO b VALUES (1, 1); INSERT INTO c VALUES (1, 1, 1, 1);
        INSERT INTO free VALUES (1)";
    let Some(mut fixture) = Fixture::new("ig_test_order", setup).await else {
        return;
    };
    use ActionKind::*;
    let counts = "SELECT concat_ws(',', (SELECT count(*) FROM a), (SELECT count(*) FROM b),
        (SELECT count(*) FROM c), (SELECT count(*) FROM free))";
    let grants = [
        "SELECT ON ig_test_order.*",
        "DROP, ALTER ON ig_test_order.a",
        "DROP, ALTER ON ig_test_order.b",
        "DROP ON ig_test_order.free",
    ];
    let limited = fixture.open_as("ig_orderly", &grants).await;
    let is_blocked = |error: &Option<String>| {
        let error = error.as_deref().unwrap();
        assert!(
            error.starts_with("Table 'c': DROP command denied"),
            "{error}"
        );
    };

    let errors = limited.act(Truncate, &["a"], true).await;
    is_blocked(&errors[0]);
    assert_eq!(fixture.single(counts).await, "1,1,1,1");
    for action in [Truncate, Drop] {
        let errors = limited.act(action, &["a", "b", "c"], false).await;
        is_blocked(&errors[0]);
        is_blocked(&errors[1]);
        assert!(
            errors[2]
                .as_ref()
                .unwrap()
                .starts_with("DROP command denied")
        );
        assert_eq!(fixture.single(counts).await, "1,1,1,1", "{action:?}");
    }
    let errors = limited.act(Truncate, &["a", "free", "b", "c"], false).await;
    assert!(errors[0].is_some() && errors[1].is_none());
    assert_eq!(fixture.single(counts).await, "1,1,1,0");
    assert_eq!(fixture.act(Truncate, &["a"], true).await, [None]);
    assert_eq!(fixture.single(counts).await, "0,0,0,0");
    fixture.run("DROP USER ig_orderly").await;
    fixture.drop().await;
}

#[tokio::test]
async fn puts_foreign_keys_back_when_a_table_is_not_dropped() {
    let setup = "CREATE TABLE parent (id int, other int, PRIMARY KEY (id, other));
        CREATE TABLE gone (id int PRIMARY KEY);
        CREATE TABLE child (id int, `ô, ``x``` int, CONSTRAINT `khoá, 1` FOREIGN KEY (id, `ô, ``x```)
            REFERENCES parent (id, other) ON DELETE CASCADE ON UPDATE SET NULL,
            CONSTRAINT to_gone FOREIGN KEY (id) REFERENCES gone (id));
        INSERT INTO parent VALUES (1, 1); INSERT INTO gone VALUES (1); INSERT INTO child VALUES (1, 1);
        CREATE TABLE shut (id int, CONSTRAINT shut_gone FOREIGN KEY (id) REFERENCES gone (id))";
    let Some(mut fixture) = Fixture::new("ig_test_keys_back", setup).await else {
        return;
    };
    use ActionKind::Drop;
    let keys = "SELECT group_concat(CONSTRAINT_NAME, DELETE_RULE, UPDATE_RULE ORDER BY CONSTRAINT_NAME)
        FROM information_schema.REFERENTIAL_CONSTRAINTS WHERE CONSTRAINT_SCHEMA = 'ig_test_keys_back'";
    let before = fixture.single(keys).await;
    if !is_mariadb() {
        let grants = [
            "SELECT ON ig_test_keys_back.*",
            "ALTER ON ig_test_keys_back.child",
        ];
        let limited = fixture.open_as("ig_keyless", &grants).await;
        let errors = limited.act(Drop, &["parent"], true).await;
        let error = errors[0].as_ref().unwrap();
        let (reason, statement) = error.split_once("again, run:\n").unwrap();
        assert!(reason.starts_with("DROP command denied"), "{error}");
        assert_ne!(fixture.single(keys).await, before);
        fixture.run(statement).await;
        assert_eq!(fixture.single(keys).await, before);
    }
    let grants = [
        "SELECT, REFERENCES ON ig_test_keys_back.*",
        "ALTER ON ig_test_keys_back.child",
        "DROP ON ig_test_keys_back.gone",
    ];
    let limited = fixture.open_as("ig_keyless", &grants).await;

    let errors = limited.act(Drop, &["parent"], true).await;
    let error = errors[0].as_ref().unwrap();
    assert!(
        error.starts_with("DROP command denied") && !error.contains('\n'),
        "{error}"
    );
    assert_eq!(fixture.single(keys).await, before);
    let errors = limited.act(Drop, &["gone", "parent"], true).await;
    for error in &errors {
        let error = error.as_ref().unwrap();
        assert!(
            error.starts_with("ALTER command denied") && !error.contains('\n'),
            "{error}"
        );
    }
    assert_eq!(fixture.single(keys).await, before);

    fixture.run("DROP TABLE shut").await;
    let errors = limited.act(Drop, &["gone", "parent"], true).await;
    assert!(errors[0].is_none() && errors[1].is_some(), "{errors:?}");
    let left = fixture.single(keys).await;
    assert_eq!(left, "khoá, 1CASCADESET NULL");
    fixture.run("DROP USER ig_keyless").await;
    fixture.drop().await;
}

#[tokio::test]
async fn reports_a_locked_table_within_the_lock_timeout() {
    let setup = "CREATE TABLE locked (id int PRIMARY KEY, note varchar(20));
        INSERT INTO locked VALUES (1, 'needle');
        CREATE TABLE free (id int PRIMARY KEY, note varchar(20));
        INSERT INTO free VALUES (1, 'needle');
        LOCK TABLES locked WRITE";
    let Some(mut fixture) = Fixture::new("ig_test_locked", setup).await else {
        return;
    };
    let driver = fixture.driver.clone();
    let table = fixture.table("locked");
    let search = everything();

    let started = Instant::now();
    let (rows, tables) = tokio::join!(
        driver.search_rows(table, &search),
        driver.tables("ig_test_locked", "-")
    );
    let elapsed = started.elapsed();
    let found = driver.find_text("ig_test_locked", "-", "needle", 10).await;
    fixture.run("UNLOCK TABLES").await;

    assert!(message(rows.unwrap_err()).contains("Lock wait timeout exceeded"));
    assert_eq!(tables.unwrap().len(), 2);
    assert!(elapsed < Duration::from_millis(5800), "{elapsed:?}");
    let found = found.unwrap();
    assert_eq!(found.skipped, ["locked"]);
    assert_eq!(found.matches[0].table, "free");
    fixture.drop().await;
}

#[tokio::test]
async fn finds_text_in_every_table() {
    let mut setup: Vec<_> = (1..=30)
        .map(|i| {
            format!(
                "CREATE TABLE t{i} (id int PRIMARY KEY, a varchar(50), b text CHARACTER SET latin1);
                INSERT INTO t{i} VALUES (1, 'Phiếu Đặt {i}', 'caf\u{e9}'), (2, NULL, 'x')"
            )
        })
        .collect();
    setup.push("CREATE TABLE plain (id int PRIMARY KEY, raw blob)".to_owned());
    let Some(fixture) = Fixture::new("ig_test_find", &setup.join(";")).await else {
        return;
    };
    let find = |text| fixture.driver.find_text(&fixture.database, "-", text, 5);

    for (text, count) in [("phiếu đặt", 30), ("ĐẶT 7", 1), ("CAFÉ", 30), ("phieu", 0)] {
        let found = find(text).await.unwrap();
        assert_eq!(found.matches.len(), count, "{text}");
        assert_eq!(found.skipped, Vec::<String>::new());
    }
    fixture.drop().await;
}
