mod support;

use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

use ig_core::{
    ActionKind, AppError, Cell, CellInput, ColumnKind, ErrorCode, Filter, FilterOp, RowKey,
    RowSearch, RowUpdate, RowValues, Sort, SqlDriver, TableAction, TableKind, TablePath,
};
use support::{Server, open, quote};
use tokio_postgres::Client;

const HOSTILE: &str = r#"'; DROP TABLE victim; -- " \ $1 %_"#;

struct Fixture {
    server: Server,
    database: String,
    client: Client,
    driver: Arc<dyn SqlDriver>,
}

impl Fixture {
    async fn new(database: &str, setup: &str) -> Option<Self> {
        let server = Server::from_env().await?;
        let client = server.create_database(database).await;
        client.batch_execute(setup).await.unwrap();
        let driver = server.driver(database).await;
        Some(Self {
            server,
            database: database.to_owned(),
            client,
            driver,
        })
    }

    fn table<'a>(&'a self, table: &'a str) -> TablePath<'a> {
        TablePath {
            database: &self.database,
            schema: "public",
            table,
        }
    }

    async fn first_column(&self, table: &str, search: &RowSearch) -> Vec<String> {
        let page = self.driver.search_rows(self.table(table), search).await;
        let rows = page.unwrap().rows.into_iter();
        rows.map(|row| row[0].clone().unwrap().text).collect()
    }

    async fn single(&self, query: &str) -> i64 {
        self.client.query_one(query, &[]).await.unwrap().get(0)
    }

    async fn update(&self, table: &str, update: &RowUpdate) -> Result<u64, AppError> {
        let updated = self.driver.update_rows(self.table(table), update).await;
        updated.map(|updated| updated.affected)
    }

    async fn act(&self, action: ActionKind, tables: &[&str], cascade: bool) -> Vec<Option<String>> {
        let action = TableAction {
            action,
            tables: tables.iter().map(|&table| table.to_owned()).collect(),
            cascade,
        };
        let results = self
            .driver
            .run_table_action(&self.database, "public", &action)
            .await
            .unwrap()
            .results;
        let names: Vec<_> = results.iter().map(|result| result.table.as_str()).collect();
        assert_eq!(names, tables);
        results.into_iter().map(|result| result.error).collect()
    }

    async fn drop(self) {
        self.server.drop_database(&self.database).await;
    }
}

fn everything() -> RowSearch {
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

fn message(error: AppError) -> String {
    assert_eq!(error.code, ErrorCode::QueryFailed);
    error.message.unwrap()
}

#[tokio::test]
async fn describes_columns() {
    let Some(fixture) = Fixture::new(
        "ig_test_columns",
        "CREATE TYPE mood AS ENUM ('sad', 'ok');
        CREATE DOMAIN short AS varchar(5) NOT NULL;
        CREATE DOMAIN shorter AS short DEFAULT 'x';
        CREATE SCHEMA other;
        CREATE TABLE other.parent (a int, b int, PRIMARY KEY (a, b), UNIQUE (a));
        CREATE TABLE sample (
            id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
            a int REFERENCES other.parent (a), b int,
            code varchar(10) NOT NULL DEFAULT 'x', price numeric(10, 2), flag boolean, day date,
            hour time, moment timestamptz, body jsonb, raw bytea, feeling mood, tags text[],
            token uuid, address inet, label shorter, doubled int GENERATED ALWAYS AS (b * 2) STORED,
            FOREIGN KEY (a, b) REFERENCES other.parent
        );
        COMMENT ON TABLE sample IS 'Mẫu';
        COMMENT ON COLUMN sample.code IS 'Mã';
        CREATE VIEW sample_view AS SELECT id, code FROM sample",
    )
    .await
    else {
        return;
    };

    let table = fixture.driver.columns(fixture.table("sample")).await;
    let view = fixture.driver.columns(fixture.table("sample_view")).await;
    let missing = fixture.driver.columns(fixture.table("nothing")).await;

    let (table, view) = (table.unwrap(), view.unwrap());
    let kinds: Vec<_> = table
        .columns
        .iter()
        .map(|c| (c.name.as_str(), c.type_name.as_str(), c.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("id", "bigint", ColumnKind::Number),
            ("a", "integer", ColumnKind::Number),
            ("b", "integer", ColumnKind::Number),
            ("code", "character varying(10)", ColumnKind::Text),
            ("price", "numeric(10,2)", ColumnKind::Number),
            ("flag", "boolean", ColumnKind::Boolean),
            ("day", "date", ColumnKind::Date),
            ("hour", "time without time zone", ColumnKind::Time),
            ("moment", "timestamp with time zone", ColumnKind::Timestamp),
            ("body", "jsonb", ColumnKind::Json),
            ("raw", "bytea", ColumnKind::Binary),
            ("feeling", "mood", ColumnKind::Enum),
            ("tags", "text[]", ColumnKind::Array),
            ("token", "uuid", ColumnKind::Uuid),
            ("address", "inet", ColumnKind::Other),
            ("label", "shorter", ColumnKind::Text),
            ("doubled", "integer", ColumnKind::Number),
        ]
    );
    let column = |name: &str| table.columns.iter().find(|c| c.name == name).unwrap();
    let names = |test: fn(&ig_core::Column) -> bool| {
        let found = table.columns.iter().filter(|c| test(c));
        found.map(|c| c.name.as_str()).collect::<Vec<_>>()
    };
    assert_eq!(
        (table.kind, table.comment.as_deref()),
        (TableKind::Table, Some("Mẫu"))
    );
    assert_eq!(table.row_key, ["id"]);
    assert_eq!(names(|c| c.primary_key), ["id"]);
    assert_eq!(names(|c| !c.nullable), ["id", "code", "label"]);
    assert_eq!(names(|c| c.has_default), ["id", "code", "label", "doubled"]);
    assert_eq!(names(|c| c.generated), ["id", "doubled"]);
    assert_eq!(column("code").comment.as_deref(), Some("Mã"));
    assert_eq!(
        column("feeling").enum_values,
        Some(vec!["sad".to_owned(), "ok".to_owned()])
    );
    let reference = column("a").references.as_ref().unwrap();
    assert_eq!(
        (
            reference.schema.as_str(),
            reference.table.as_str(),
            reference.column.as_str()
        ),
        ("other", "parent", "a")
    );
    assert_eq!(column("b").references.as_ref().unwrap().column, "b");
    assert_eq!(column("id").references, None);
    assert_eq!(view.kind, TableKind::View);
    assert!(view.row_key.is_empty());
    assert_eq!(missing.unwrap_err().code, ErrorCode::TableNotFound);
    fixture.drop().await;
}

#[tokio::test]
async fn chooses_the_row_key() {
    let Some(fixture) = Fixture::new(
        "ig_test_row_key",
        "CREATE TABLE two (b int, a int, u int NOT NULL UNIQUE, PRIMARY KEY (b, a));
        CREATE TABLE not_null (a int, b int NOT NULL UNIQUE);
        CREATE TABLE nullable (a int UNIQUE);
        CREATE TABLE partial (a int NOT NULL);
        CREATE UNIQUE INDEX ON partial (a) WHERE a > 0;
        CREATE TABLE computed (a text NOT NULL);
        CREATE UNIQUE INDEX ON computed (lower(a));
        CREATE TABLE late (a int NOT NULL UNIQUE DEFERRABLE);
        CREATE TABLE included (a int NOT NULL, b int);
        CREATE UNIQUE INDEX ON included (a) INCLUDE (b);
        CREATE TABLE parts (a int PRIMARY KEY) PARTITION BY RANGE (a);
        CREATE TABLE parts_low PARTITION OF parts FOR VALUES FROM (0) TO (10)",
    )
    .await
    else {
        return;
    };
    let cases: [(&str, &[&str]); 9] = [
        ("two", &["b", "a"]),
        ("not_null", &["b"]),
        ("nullable", &[]),
        ("partial", &[]),
        ("computed", &[]),
        ("late", &[]),
        ("included", &["a"]),
        ("parts", &["a"]),
        ("parts_low", &["a"]),
    ];

    for (table, expected) in cases {
        let columns = fixture.driver.columns(fixture.table(table)).await.unwrap();
        assert_eq!(columns.row_key, expected, "{table}");
    }
    fixture.drop().await;
}

#[tokio::test]
async fn handles_special_names() {
    let name = r#"Đơn "hàng" 'x' %_\"#;
    let columns = ["select", r#"mã "số""#, "Tên khách", "row", "$1", "key"];
    let quoted = columns.map(quote);
    let setup = format!(
        "CREATE TABLE {0} ({1} int, {2} text, {3} text, {4} text, {5} json, {6} text,
            PRIMARY KEY ({1}, {2}));
        INSERT INTO {0} VALUES (10, 'a''b', 'An', 'r', '{{}}', 'k'), (9, 'b', 'Bình', 'q', '[]', 'l')",
        quote(name),
        quoted[0],
        quoted[1],
        quoted[2],
        quoted[3],
        quoted[4],
        quoted[5],
    );
    let Some(fixture) = Fixture::new("ig_test_names", &setup).await else {
        return;
    };
    let table = fixture.table(name);

    for column in columns {
        for descending in [false, true] {
            let sort = Sort {
                column: column.to_owned(),
                descending,
            };
            let search = RowSearch {
                filters: vec![
                    filter(Some(column), FilterOp::IsNotNull, None),
                    filter(Some(column), FilterOp::Ne, Some("0")),
                ],
                sorts: vec![sort],
                ..everything()
            };
            let page = fixture.driver.search_rows(table, &search).await.unwrap();
            assert_eq!(page.columns, columns);
            let first = page.rows[0][0].clone().unwrap().text;
            let is_ten_first = matches!(column, "select" | "$1") == descending;
            let is_ten_first = if column == "row" {
                descending
            } else {
                is_ten_first
            };
            let expected = if is_ten_first { "10" } else { "9" };
            let written = fixture.client.query(&page.sql, &[]).await.unwrap();
            assert_eq!(first, expected, "{}", page.sql);
            assert_eq!(written[0].get::<_, i32>(0).to_string(), expected);
        }
    }

    let first = key(&[("select", "10"), (columns[1], "a'b")]);
    let cells = fixture.driver.get_row(table, &first).await.unwrap().cells;
    assert_eq!(cells[2], cell("An"));
    let update = change(
        vec![first.clone()],
        [("Tên khách", value("Ân")), ("row", value("s"))],
    );
    assert_eq!(fixture.update(name, &update).await.unwrap(), 1);
    let new = values([
        ("select", value("11")),
        (columns[1], value("c")),
        ("$1", value("1")),
    ]);
    let inserted = fixture.driver.insert_row(table, &new).await.unwrap();
    let inserted = inserted.key.unwrap();
    assert_eq!(inserted, key(&[("select", "11"), (columns[1], "c")]));
    let deleted = fixture.driver.delete_rows(table, &[first, inserted]).await;
    assert_eq!(deleted.unwrap().affected, 2);
    let count = fixture.driver.count_rows(table, &[]).await.unwrap();
    assert_eq!((count.count, count.exact), (1, true));
    assert_eq!(
        fixture.act(ActionKind::Vacuum, &[name], false).await,
        [None]
    );
    assert_eq!(
        fixture.act(ActionKind::Truncate, &[name], false).await,
        [None]
    );
    assert_eq!(fixture.act(ActionKind::Drop, &[name], false).await, [None]);
    fixture.drop().await;
}

#[tokio::test]
async fn filters_every_kind_of_column() {
    let Some(fixture) = Fixture::new(
        "ig_test_filters",
        "CREATE TYPE mood AS ENUM ('sad', 'ok', 'happy');
        CREATE DOMAIN level AS int CHECK (VALUE > 0);
        CREATE TABLE sample (
            id int PRIMARY KEY, name text, amount numeric, day date, flag bool, body jsonb,
            tags text[], feeling mood, plain json, spot point, code char(4), rank level, raw bytea,
            moment timestamptz, token uuid
        );
        INSERT INTO sample VALUES
            (1, 'Táo', 9.50, '2026-01-09', true, '{\"a\": 1}', '{x,y}', 'sad', '{\"p\":1}',
                '(1,2)', 'ab', 1, '\\x01ff', '2026-01-09 00:00+00', '00000000-0000-0000-0000-000000000001'),
            (2, 'táo tàu', 10, '2026-01-10', false, '[1, 2]', '{z}', 'ok', '[1]',
                '(3,4)', 'abc', 2, '\\x02', '2026-01-10 00:00+00', '00000000-0000-0000-0000-000000000002'),
            (3, '', 100, '2026-02-01', true, 'null', '{}', 'happy', '\"q\"',
                '(5,6)', 'b', 3, '\\x', '2026-02-01 00:00+00', '00000000-0000-0000-0000-000000000003');
        INSERT INTO sample (id) VALUES (4)",
    )
    .await
    else {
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
        ("name", StartsWith, "táo", "1 2"),
        ("name", In, r#""", Táo"#, "1 3"),
        ("name", Lt, "a", "1 3"),
        ("amount", Eq, "9.5", "1"),
        ("amount", Gt, "9.5", "2 3"),
        ("amount", Ge, "10", "2 3"),
        ("amount", Lt, "10", "1"),
        ("amount", Le, "10", "1 2"),
        ("amount", Contains, ".5", "1"),
        ("day", Eq, "2026-01-10", "2"),
        ("day", Gt, "2026-01-09", "2 3"),
        ("day", StartsWith, "2026-01", "1 2"),
        ("moment", Le, "2026-01-10 07:00+07", "1 2"),
        ("flag", Eq, "true", "1 3"),
        ("flag", Ne, "t", "2"),
        ("flag", In, "false", "2"),
        ("body", Eq, r#"{"a":1}"#, "1"),
        ("body", Ne, "null", "1 2"),
        ("body", Contains, r#""a": 1"#, "1"),
        ("body", In, r#""{""a"":1}", null"#, "1 3"),
        ("plain", Eq, "[1]", "2"),
        ("plain", Contains, "Q", "3"),
        ("tags", Eq, "{x, y}", "1"),
        ("tags", Ne, "{}", "1 2"),
        ("tags", Contains, "Z", "2"),
        ("tags", In, r#""{x,y}",{}"#, "1 3"),
        ("feeling", Eq, "ok", "2"),
        ("feeling", Ge, "ok", "2 3"),
        ("feeling", In, "sad,happy", "1 3"),
        ("feeling", Contains, "A", "1 3"),
        ("spot", Eq, "(3,4)", "2"),
        ("code", Eq, "ab", "1"),
        ("code", Eq, "abcde", ""),
        ("rank", Gt, "1", "2 3"),
        ("raw", Eq, r"\x02", "2"),
        ("raw", StartsWith, r"\x01", "1"),
        ("token", Eq, "00000000-0000-0000-0000-000000000003", "3"),
        ("id", NotIn, "1, 3,9", "2 4"),
        ("name", NotIn, r#""", Táo"#, "2"),
        ("name", NotContains, "TÁO", "3"),
        ("amount", NotContains, ".5", "2 3"),
        ("tags", NotContains, "Z", "1 3"),
        ("feeling", NotIn, "sad,happy", "2"),
        ("body", NotIn, r#""{""a"":1}", null"#, "2"),
        ("name", Matches, "^T", "1"),
        ("name", Matches, r"t[aà]u$", "2"),
        ("name", Matches, " ", "2"),
        ("name", NotMatches, "^T", "2 3"),
        ("id", Matches, "^[13]$", "1 3"),
        ("day", Matches, r"^\d{4}-01", "1 2"),
        ("tags", NotMatches, "z", "1 3"),
        ("raw", Matches, "ff$", "1"),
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
        assert_eq!(ids.join(" "), expected, "{}", page.sql);
        let written = fixture.client.query(&page.sql, &[]).await.unwrap();
        assert_eq!(written.len(), ids.len(), "{}", page.sql);
        let counted = fixture
            .driver
            .count_rows(fixture.table("sample"), &search.filters)
            .await;
        assert_eq!(counted.unwrap().count, ids.len() as i64);
    }

    let columns = fixture
        .driver
        .columns(fixture.table("sample"))
        .await
        .unwrap()
        .columns;
    for column in &columns[1..] {
        let search = filtered(Some(&column.name), IsNull, None);
        assert_eq!(
            fixture.first_column("sample", &search).await,
            ["4"],
            "{}",
            column.name
        );
        let search = filtered(Some(&column.name), IsNotNull, None);
        assert_eq!(
            fixture.first_column("sample", &search).await,
            ["1", "2", "3"]
        );
    }

    let anywhere: &[(FilterOp, Option<&str>, &str)] = &[
        (Contains, Some("táo"), "1 2"),
        (Contains, Some("2026-02"), "3"),
        (Eq, Some("happy"), "3"),
        (Ne, Some("ok"), "1 3 4"),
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

    let both = RowSearch {
        filters: vec![
            filter(Some("flag"), Eq, Some("true")),
            filter(Some("amount"), Gt, Some("50")),
        ],
        ..everything()
    };
    assert_eq!(fixture.first_column("sample", &both).await, ["3"]);

    let wrong = filtered(Some("id"), Eq, Some("abc"));
    let error = fixture
        .driver
        .search_rows(fixture.table("sample"), &wrong)
        .await;
    let error = message(error.unwrap_err());
    assert_eq!(error, "invalid input syntax for type integer: \"abc\"");
    let unknown = filtered(Some("nothing"), Eq, Some("1"));
    let error = fixture
        .driver
        .search_rows(fixture.table("sample"), &unknown)
        .await;
    assert_eq!(
        message(error.unwrap_err()),
        "column \"nothing\" does not exist"
    );
    for op in [Matches, NotMatches] {
        let broken = filtered(Some("name"), op, Some("a("));
        let error = fixture
            .driver
            .search_rows(fixture.table("sample"), &broken)
            .await;
        assert_eq!(
            message(error.unwrap_err()),
            "invalid regular expression: parentheses () not balanced"
        );
    }
    for op in [Eq, Contains, In, NotContains, NotIn, Matches, NotMatches] {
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
    let Some(fixture) = Fixture::new(
        "ig_test_patterns",
        r"CREATE TABLE sample (note text PRIMARY KEY);
        INSERT INTO sample VALUES ('100%'), ('100 percent'), ('a_b'), ('axb'), ('c:\dir'), ('it''s')",
    )
    .await
    else {
        return;
    };
    let cases = [
        ("0%", "100%"),
        ("%", "100%"),
        ("a_", "a_b"),
        ("_", "a_b"),
        (r"\", r"c:\dir"),
        (r":\d", r"c:\dir"),
        ("'", "it's"),
    ];

    for (text, expected) in cases {
        let search = filtered(Some("note"), FilterOp::Contains, Some(text));
        assert_eq!(fixture.first_column("sample", &search).await, [expected]);
        let search = filtered(Some("note"), FilterOp::NotContains, Some(text));
        let others = fixture.first_column("sample", &search).await;
        assert_eq!(others.len(), 5, "{text}");
        assert!(!others.contains(&expected.to_owned()), "{text}");
        let found = fixture
            .driver
            .find_text(&fixture.database, "public", text, 10)
            .await
            .unwrap();
        assert_eq!(found.matches[0].count, 1, "{text}");
    }
    let search = filtered(Some("note"), FilterOp::StartsWith, Some("a_"));
    assert_eq!(fixture.first_column("sample", &search).await, ["a_b"]);
    fixture.drop().await;
}

#[tokio::test]
async fn treats_every_input_as_data() {
    let Some(fixture) = Fixture::new(
        "ig_test_injection",
        "CREATE TABLE victim (id text PRIMARY KEY, note text, tags text[]);
        INSERT INTO victim VALUES ('1', 'one', '{}'), ('2', 'two', '{}')",
    )
    .await
    else {
        return;
    };
    let table = fixture.table("victim");
    let driver = &fixture.driver;

    for op in [
        FilterOp::Eq,
        FilterOp::Lt,
        FilterOp::Contains,
        FilterOp::StartsWith,
        FilterOp::In,
        FilterOp::NotContains,
        FilterOp::NotIn,
    ] {
        for column in [Some("note"), None] {
            let page = driver
                .search_rows(table, &filtered(column, op, Some(HOSTILE)))
                .await;
            let page = page.unwrap();
            fixture.client.query(&page.sql, &[]).await.unwrap();
        }
    }
    for search in [
        filtered(Some(HOSTILE), FilterOp::Eq, Some("1")),
        RowSearch {
            sorts: vec![Sort {
                column: HOSTILE.to_owned(),
                descending: false,
            }],
            ..everything()
        },
        RowSearch {
            columns: Some(vec![HOSTILE.to_owned()]),
            ..everything()
        },
    ] {
        let error = driver.search_rows(table, &search).await.unwrap_err();
        assert!(message(error).contains("does not exist"));
    }

    let hostile_key = key(&[("id", HOSTILE)]);
    let missing = driver.get_row(table, &hostile_key).await.unwrap_err();
    assert_eq!(missing.code, ErrorCode::RowNotFound);
    let missing = driver
        .delete_rows(table, std::slice::from_ref(&hostile_key))
        .await;
    assert_eq!(missing.unwrap_err().code, ErrorCode::RowNotFound);
    let error = driver.columns(fixture.table(HOSTILE)).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::TableNotFound);
    let error = driver
        .insert_row(table, &values([(HOSTILE, value("1"))]))
        .await
        .unwrap_err();
    assert!(message(error).contains("does not exist"));

    let new = values([("id", value(HOSTILE)), ("note", value(HOSTILE))]);
    let inserted = driver.insert_row(table, &new).await.unwrap();
    assert_eq!(inserted.key, Some(hostile_key.clone()));
    let update = RowUpdate {
        original: Some(BTreeMap::from([(
            "note".to_owned(),
            Some(HOSTILE.to_owned()),
        )])),
        ..change(vec![hostile_key.clone()], [("note", value("')--"))])
    };
    assert_eq!(fixture.update("victim", &update).await.unwrap(), 1);
    let cells = driver.get_row(table, &hostile_key).await.unwrap().cells;
    assert_eq!(cells, [cell(HOSTILE), cell("')--"), None]);

    let error = fixture
        .driver
        .run_table_action(
            &fixture.database,
            "public",
            &TableAction {
                action: ActionKind::Drop,
                tables: vec![HOSTILE.to_owned()],
                cascade: true,
            },
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::TableNotFound);
    let found = driver
        .find_text(&fixture.database, "public", HOSTILE, 10)
        .await;
    assert_eq!(found.unwrap().matches[0].column, "id");
    assert_eq!(fixture.single("SELECT count(*) FROM victim").await, 3);
    fixture.drop().await;
}

#[tokio::test]
async fn reads_values_exactly() {
    let Some(fixture) = Fixture::new(
        "ig_test_values",
        r#"CREATE TABLE sample (id bigint PRIMARY KEY, big numeric, moment timestamptz, tags int[],
            body jsonb, raw bytea, note text, blank text, nothing text, flag bool);
        INSERT INTO sample VALUES (9223372036854775807, 12345678901234567890.123456789000,
            '2026-01-02 03:04:05.678901+00', '{{1,2},{3,NULL}}', '{"n": 1e400}',
            decode(repeat('ab', 50), 'hex'), repeat('ế', 30), '', NULL, true)"#,
    )
    .await
    else {
        return;
    };
    let table = fixture.table("sample");
    let search = RowSearch {
        text_limit: 20,
        ..everything()
    };

    let page = fixture.driver.search_rows(table, &search).await.unwrap();
    let whole = fixture
        .driver
        .get_row(table, &page.keys.as_ref().unwrap()[0])
        .await;

    let cells = &page.rows[0];
    assert_eq!(cells[0], cell("9223372036854775807"));
    assert_eq!(cells[3], cell("{{1,2},{3,NULL}}"));
    assert_eq!(cells[7..], [cell(""), None, cell("true")]);
    for (index, text) in [
        (1, "12345678901234567890".to_owned()),
        (5, format!(r"\x{}", "ab".repeat(9))),
        (6, "ế".repeat(20)),
    ] {
        let expected = Cell {
            text,
            truncated: true,
        };
        assert_eq!(cells[index], Some(expected));
    }
    assert_eq!(page.keys, Some(vec![key(&[("id", "9223372036854775807")])]));

    let whole = whole.unwrap().cells;
    assert_eq!(whole[1], cell("12345678901234567890.123456789000"));
    assert!(whole[2].as_ref().unwrap().text.contains("05.678901"));
    assert_eq!(whole[5], cell(&format!(r"\x{}", "ab".repeat(50))));
    assert_eq!(whole[6], cell(&"ế".repeat(30)));
    assert_eq!(whole[8], None);
    fixture.drop().await;
}

#[tokio::test]
async fn never_receives_more_than_the_text_limit() {
    let Some(fixture) = Fixture::new(
        "ig_test_large",
        "CREATE TABLE sample (id int PRIMARY KEY, note text, raw bytea);
        INSERT INTO sample VALUES (1, repeat('x', 100000000), decode(repeat('00', 50000000), 'hex'))",
    )
    .await
    else {
        return;
    };

    let started = Instant::now();
    let page = fixture
        .driver
        .search_rows(fixture.table("sample"), &everything())
        .await;
    let elapsed = started.elapsed();

    let row = &page.unwrap().rows[0];
    for value in &row[1..] {
        let value = value.as_ref().unwrap();
        assert_eq!((value.text.len(), value.truncated), (200, true));
    }
    println!("100 MB cells, first page: {elapsed:?}");
    assert!(elapsed < Duration::from_secs(3), "{elapsed:?}");
    fixture.drop().await;
}

#[tokio::test]
async fn pages_through_rows_in_a_stable_order() {
    let Some(fixture) = Fixture::new(
        "ig_test_pages",
        "CREATE TABLE sample (id int PRIMARY KEY, same int);
        INSERT INTO sample SELECT i, 1 FROM generate_series(25, 1, -1) i;
        CREATE TABLE keyless (note text);
        INSERT INTO keyless VALUES ('a'), ('b')",
    )
    .await
    else {
        return;
    };
    let mut ids = Vec::new();

    for offset in [0, 10, 20] {
        let search = RowSearch {
            sorts: vec![Sort {
                column: "same".to_owned(),
                descending: true,
            }],
            columns: Some(vec!["same".to_owned()]),
            limit: 10,
            offset,
            ..everything()
        };
        let page = fixture
            .driver
            .search_rows(fixture.table("sample"), &search)
            .await;
        let page = page.unwrap();
        assert_eq!(page.columns, ["same"]);
        assert_eq!(page.has_more, offset < 20);
        ids.extend(
            page.keys
                .unwrap()
                .into_iter()
                .map(|key| key.0["id"].clone().unwrap()),
        );
    }
    let keyless = fixture
        .driver
        .search_rows(fixture.table("keyless"), &everything())
        .await;

    let expected: Vec<_> = (1..=25).map(|id| id.to_string()).collect();
    assert_eq!(ids, expected);
    let keyless = keyless.unwrap();
    assert_eq!((keyless.keys, keyless.rows.len()), (None, 2));
    assert_eq!(keyless.sql, "SELECT * FROM public.keyless LIMIT 100");
    fixture.drop().await;
}

#[tokio::test]
async fn inserts_rows() {
    let Some(fixture) = Fixture::new(
        "ig_test_insert",
        "CREATE DOMAIN short AS varchar(3);
        CREATE TABLE sample (id int GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
            note text DEFAULT 'none', code varchar(3), label short, stamp date, tags text[]);
        CREATE TABLE keyless (note text);
        CREATE VIEW notes AS SELECT note FROM keyless;
        CREATE VIEW total AS SELECT count(*) AS total FROM keyless",
    )
    .await
    else {
        return;
    };
    let table = fixture.table("sample");
    let driver = &fixture.driver;

    let new = values([
        ("note", value("")),
        ("code", CellInput::Null),
        ("stamp", expression("current_date -- today")),
        ("tags", value(r#"{a,"b c"}"#)),
    ]);
    let first = driver.insert_row(table, &new).await.unwrap().key.unwrap();
    let defaults = values([("note", CellInput::Default), ("id", CellInput::Default)]);
    let second = driver
        .insert_row(table, &defaults)
        .await
        .unwrap()
        .key
        .unwrap();
    let third = driver
        .insert_row(table, &values([]))
        .await
        .unwrap()
        .key
        .unwrap();

    let cells = driver.get_row(table, &first).await.unwrap().cells;
    assert_eq!(first, key(&[("id", "1")]));
    assert_eq!(cells[1..4], [cell(""), None, None]);
    assert!(cells[4].is_some());
    assert_eq!(cells[5], cell(r#"{a,"b c"}"#));
    for key in [second, third] {
        let cells = driver.get_row(table, &key).await.unwrap().cells;
        assert_eq!(cells[1], cell("none"));
    }

    for (column, text, expected) in [
        (
            "code",
            "abcd",
            "value too long for type character varying(3)",
        ),
        (
            "label",
            "abcd",
            "value too long for type character varying(3)",
        ),
        ("id", "x", "invalid input syntax for type integer: \"x\""),
        (
            "id",
            "1",
            "duplicate key value violates unique constraint \"sample_pkey\"",
        ),
        (
            "note",
            "a\0b",
            "invalid byte sequence for encoding \"UTF8\": 0x00",
        ),
    ] {
        let error = driver
            .insert_row(table, &values([(column, value(text))]))
            .await;
        assert_eq!(message(error.unwrap_err()), expected);
    }
    let error = driver
        .insert_row(
            table,
            &values([("note", expression("1); DROP TABLE sample; --"))]),
        )
        .await;
    assert!(message(error.unwrap_err()).contains("syntax error"));

    let note = values([("note", value("x"))]);
    for name in ["keyless", "notes"] {
        let inserted = driver.insert_row(fixture.table(name), &note).await.unwrap();
        assert_eq!(inserted.key, None);
    }
    let error = driver
        .insert_row(fixture.table("total"), &values([("total", value("1"))]))
        .await;
    assert!(message(error.unwrap_err()).contains("cannot insert into"));
    assert_eq!(fixture.single("SELECT count(*) FROM keyless").await, 2);
    assert_eq!(fixture.single("SELECT count(*) FROM sample").await, 3);
    fixture.drop().await;
}

#[tokio::test]
async fn updates_rows() {
    let Some(fixture) = Fixture::new(
        "ig_test_update",
        "CREATE TABLE sample (a int, b text, note text, amount float8, raw bytea, PRIMARY KEY (a, b));
        INSERT INTO sample VALUES (1, 'x', 'one', 0.1, '\\x01'), (1, 'y', 'two', 0.2, NULL),
            (2, 'x', NULL, NULL, NULL);
        CREATE TABLE keyless (note text);
        INSERT INTO keyless VALUES ('a')",
    )
    .await
    else {
        return;
    };
    let row = |a: &str, b: &str| key(&[("a", a), ("b", b)]);

    let both = vec![row("1", "x"), row("1", "y")];
    let update = change(both, [("note", expression("upper(note)"))]);
    assert_eq!(fixture.update("sample", &update).await.unwrap(), 2);
    let shouted = "SELECT count(*) FROM sample WHERE note IN ('ONE', 'TWO')";
    assert_eq!(fixture.single(shouted).await, 2);

    let twice = vec![row("2", "x"), row("2", "x")];
    let update = change(twice, [("note", value("")), ("a", value("3"))]);
    assert_eq!(fixture.update("sample", &update).await.unwrap(), 1);
    let empty = "SELECT count(*) FROM sample WHERE a = 3 AND note = ''";
    assert_eq!(fixture.single(empty).await, 1);

    let with_missing = vec![row("1", "x"), row("9", "x")];
    let update = change(with_missing, [("note", value("lost"))]);
    let error = fixture.update("sample", &update).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::RowNotFound);
    assert_eq!(fixture.single(shouted).await, 2);

    let error = fixture
        .update(
            "keyless",
            &change(vec![key(&[("note", "a")])], [("note", value("b"))]),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::RowNoKey);
    for keys in [
        vec![],
        vec![key(&[("a", "1")])],
        vec![key(&[("a", "1"), ("note", "ONE")])],
    ] {
        let update = change(keys, [("note", value("b"))]);
        let error = fixture.update("sample", &update).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::RequestInvalid);
    }
    let nothing = change(vec![row("1", "x")], []);
    let error = fixture.update("sample", &nothing).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::RequestInvalid);
    fixture.drop().await;
}

#[tokio::test]
async fn refuses_to_overwrite_a_changed_row() {
    let Some(mut fixture) = Fixture::new(
        "ig_test_changed",
        "CREATE TABLE sample (id int PRIMARY KEY, note text, amount float8, raw bytea);
        INSERT INTO sample VALUES (1, 'one', 0.1, '\\x01'), (2, NULL, NULL, NULL)",
    )
    .await
    else {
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

    let same = edit("1", Some("one"), Some("0.1"), Some(r"\x01"));
    assert_eq!(fixture.update("sample", &same).await.unwrap(), 1);
    let stale = fixture.update("sample", &same).await.unwrap_err();
    assert_eq!(stale.code, ErrorCode::RowChanged);
    let empty_is_not_null = edit("2", Some(""), None, None);
    let error = fixture
        .update("sample", &empty_is_not_null)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::RowChanged);
    let nulls = edit("2", None, None, None);
    assert_eq!(fixture.update("sample", &nulls).await.unwrap(), 1);
    let gone = fixture.update("sample", &edit("9", None, None, None)).await;
    assert_eq!(gone.unwrap_err().code, ErrorCode::RowNotFound);

    let transaction = fixture.client.transaction().await.unwrap();
    transaction
        .batch_execute("UPDATE sample SET note = 'theirs' WHERE id = 1")
        .await
        .unwrap();
    let mine = edit("1", Some("mine"), Some("0.1"), Some(r"\x01"));
    let path = TablePath {
        database: "ig_test_changed",
        schema: "public",
        table: "sample",
    };
    let (result, ()) = tokio::join!(fixture.driver.update_rows(path, &mine), async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        transaction.commit().await.unwrap();
    });
    assert_eq!(result.unwrap_err().code, ErrorCode::RowChanged);
    let theirs = "SELECT count(*) FROM sample WHERE note = 'theirs'";
    assert_eq!(fixture.single(theirs).await, 1);
    fixture.drop().await;
}

#[tokio::test]
async fn deletes_all_rows_or_none() {
    let Some(fixture) = Fixture::new(
        "ig_test_delete",
        "CREATE TABLE sample (id int PRIMARY KEY);
        INSERT INTO sample SELECT generate_series(1, 1000);
        CREATE TABLE child (id int REFERENCES sample);
        INSERT INTO child VALUES (1)",
    )
    .await
    else {
        return;
    };
    let keys = |ids: std::ops::RangeInclusive<i32>| {
        ids.map(|id| key(&[("id", &id.to_string())]))
            .collect::<Vec<_>>()
    };
    let table = fixture.table("sample");
    let count = "SELECT count(*) FROM sample";

    let missing = fixture.driver.delete_rows(table, &keys(999..=1001)).await;
    assert_eq!(missing.unwrap_err().code, ErrorCode::RowNotFound);
    let referenced = fixture.driver.delete_rows(table, &keys(1..=2)).await;
    assert!(message(referenced.unwrap_err()).contains("foreign key constraint"));
    assert_eq!(fixture.single(count).await, 1000);
    let deleted = fixture.driver.delete_rows(table, &keys(2..=1000)).await;
    assert_eq!(deleted.unwrap().affected, 999);
    assert_eq!(fixture.single(count).await, 1);
    fixture.drop().await;
}

#[tokio::test]
async fn runs_table_actions() {
    let Some(fixture) = Fixture::new(
        "ig_test_actions",
        "CREATE TABLE a (id int PRIMARY KEY);
        CREATE TABLE b (id int PRIMARY KEY, a int REFERENCES a);
        ALTER TABLE a ADD b int REFERENCES b;
        INSERT INTO a VALUES (1);
        INSERT INTO b VALUES (1, 1);
        CREATE TABLE free (id int);
        INSERT INTO free VALUES (1);
        CREATE VIEW a_view AS SELECT id FROM a;
        CREATE MATERIALIZED VIEW a_copy AS SELECT id FROM a_view;
        CREATE TABLE parts (id int) PARTITION BY RANGE (id);
        CREATE TABLE parts_low PARTITION OF parts FOR VALUES FROM (0) TO (10)",
    )
    .await
    else {
        return;
    };
    use ActionKind::*;
    let rows = "SELECT (SELECT count(*) FROM a) + (SELECT count(*) FROM free)";
    let tables = "SELECT count(*) FROM pg_class
        WHERE relnamespace = 'public'::regnamespace AND relkind IN ('r', 'p', 'v', 'm')";

    let maintained = fixture.act(Vacuum, &["a", "a_view", "parts"], false).await;
    assert_eq!(maintained[0], None);
    assert!(maintained[1].as_ref().unwrap().contains("a_view"));
    assert_eq!(maintained[2], None);
    assert_eq!(
        fixture.act(Analyze, &["a", "a_copy"], false).await,
        [None, None]
    );

    let refused = fixture.act(Truncate, &["free", "a"], false).await;
    assert!(refused.iter().all(|error| {
        let error = error.as_ref().unwrap();
        error.contains("cannot truncate a table referenced")
    }));
    assert_eq!(fixture.single(rows).await, 2);
    assert_eq!(
        fixture.act(Truncate, &["free", "a", "b"], false).await,
        [None, None, None]
    );
    assert_eq!(fixture.single(rows).await, 0);
    assert_eq!(fixture.act(Truncate, &["a"], true).await, [None]);

    let refused = fixture.act(Drop, &["free", "a"], false).await;
    assert!(refused.iter().all(|error| {
        let error = error.as_ref().unwrap();
        error.contains("view a_view depends on table a")
    }));
    assert_eq!(fixture.single(tables).await, 7);
    let action = TableAction {
        action: Drop,
        tables: vec!["free".to_owned(), "nothing".to_owned()],
        cascade: false,
    };
    let missing = fixture
        .driver
        .run_table_action(&fixture.database, "public", &action)
        .await;
    assert_eq!(missing.unwrap_err().code, ErrorCode::TableNotFound);
    assert_eq!(fixture.single(tables).await, 7);

    let dropped = ["parts", "parts_low", "a", "a_view", "b", "a_copy"];
    assert_eq!(fixture.act(Drop, &dropped, false).await, vec![None; 6]);
    assert_eq!(fixture.single(tables).await, 1);
    fixture.drop().await;
}

#[tokio::test]
async fn reports_a_locked_table_within_the_lock_timeout() {
    let Some(mut fixture) = Fixture::new(
        "ig_test_locked",
        "CREATE TABLE locked (id int PRIMARY KEY, note text);
        INSERT INTO locked VALUES (1, 'needle');
        CREATE TABLE free (id int PRIMARY KEY, note text);
        INSERT INTO free VALUES (1, 'needle')",
    )
    .await
    else {
        return;
    };
    let database = "ig_test_locked";
    let table = TablePath {
        database,
        schema: "public",
        table: "locked",
    };
    let transaction = fixture.client.transaction().await.unwrap();
    transaction
        .batch_execute("LOCK TABLE locked IN ACCESS EXCLUSIVE MODE")
        .await
        .unwrap();
    let driver = &fixture.driver;
    let action = |action| TableAction {
        action,
        tables: vec!["locked".to_owned()],
        cascade: false,
    };
    let (vacuum, drop) = (action(ActionKind::Vacuum), action(ActionKind::Drop));

    let started = Instant::now();
    let search = everything();
    let first = async {
        tokio::join!(
            driver.search_rows(table, &search),
            driver.count_rows(table, &[]),
            driver.tables(database, "public"),
            driver.run_table_action(database, "public", &vacuum),
            driver.run_table_action(database, "public", &drop),
        )
    };
    let (rows, count, tables, vacuumed, dropped) = first.await;
    let elapsed = started.elapsed();
    let found = driver
        .find_text(database, "public", "needle", 10)
        .await
        .unwrap();
    transaction.rollback().await.unwrap();

    let expected = "canceling statement due to lock timeout";
    for error in [rows.unwrap_err(), count.unwrap_err(), tables.unwrap_err()] {
        assert_eq!(message(error), expected);
    }
    for results in [vacuumed, dropped] {
        assert_eq!(results.unwrap().results[0].error.as_deref(), Some(expected));
    }
    println!("locked table reported after {elapsed:?}");
    assert!(elapsed < Duration::from_millis(5800), "{elapsed:?}");
    assert_eq!(found.skipped, ["locked"]);
    assert_eq!(found.matches[0].table, "free");
    fixture.drop().await;
}

#[tokio::test]
async fn abandoned_requests_leave_nothing_behind() {
    let Some(mut fixture) = Fixture::new(
        "ig_test_abandoned",
        "CREATE TABLE sample (id int PRIMARY KEY, note text);
        INSERT INTO sample VALUES (1, 'one'), (2, 'two');
        CREATE VIEW slow AS SELECT i FROM generate_series(1, 600) i WHERE pg_sleep(0.1) IS NOT NULL",
    )
    .await
    else {
        return;
    };
    let database = "ig_test_abandoned";
    let path = |table| TablePath {
        database,
        schema: "public",
        table,
    };
    let driver = fixture.driver.clone();
    let transaction = fixture.client.transaction().await.unwrap();
    transaction
        .batch_execute("UPDATE sample SET note = 'busy' WHERE id = 2")
        .await
        .unwrap();
    let update = change(
        vec![key(&[("id", "1")]), key(&[("id", "2")])],
        [("note", value("x"))],
    );
    let search = everything();

    let soon = Duration::from_millis(300);
    let blocked = tokio::time::timeout(soon, driver.update_rows(path("sample"), &update)).await;
    let slow = async {
        let slow = || tokio::time::timeout(soon, driver.search_rows(path("slow"), &search));
        tokio::join!(
            slow(),
            slow(),
            slow(),
            slow(),
            slow(),
            slow(),
            slow(),
            slow()
        )
    };
    let slow = slow.await;
    assert!(blocked.is_err() && slow.0.is_err() && slow.7.is_err());
    transaction.rollback().await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;

    let sessions = "SELECT count(*) FROM pg_stat_activity
        WHERE datname = current_database() AND application_name = 'adminer-instrument'";
    let busy = format!("{sessions} AND state <> 'idle'");
    assert_eq!(fixture.single(&busy).await, 0);
    let changed = "SELECT count(*) FROM sample WHERE note = 'x'";
    assert_eq!(fixture.single(changed).await, 0);
    let notes = fixture
        .driver
        .search_rows(path("sample"), &everything())
        .await;
    assert_eq!(notes.unwrap().rows[0][1], cell("one"));

    let count = || driver.count_rows(path("sample"), &[]);
    let counts = tokio::join!(
        count(),
        count(),
        count(),
        count(),
        count(),
        count(),
        count()
    );
    assert_eq!(counts.6.unwrap().count, 2);
    assert!(fixture.single(sessions).await <= 5);
    let leaked = driver.search_rows(path("slow"), &search);
    let (leaked, quick) = tokio::join!(tokio::time::timeout(soon, leaked), async {
        let started = Instant::now();
        driver.schemas(database).await.unwrap();
        started.elapsed()
    });
    assert!(leaked.is_err() && quick < soon, "{quick:?}");
    fixture.drop().await;
}

#[tokio::test]
async fn estimates_when_counting_takes_too_long() {
    let Some(fixture) = Fixture::new(
        "ig_test_count",
        "CREATE TABLE sample (id int PRIMARY KEY);
        INSERT INTO sample SELECT generate_series(1, 5000);
        ANALYZE sample;
        CREATE VIEW slow AS SELECT id FROM sample WHERE pg_sleep(0.01) IS NOT NULL",
    )
    .await
    else {
        return;
    };
    let low = [filter(Some("id"), FilterOp::Le, Some("1000"))];

    let exact = fixture
        .driver
        .count_rows(fixture.table("sample"), &low)
        .await
        .unwrap();
    let started = Instant::now();
    let slow = fixture
        .driver
        .count_rows(fixture.table("slow"), &low)
        .await
        .unwrap();
    let elapsed = started.elapsed();

    assert_eq!((exact.count, exact.exact), (1000, true));
    assert!(!slow.exact);
    assert!((900..=1100).contains(&slow.count), "{}", slow.count);
    assert!(elapsed < Duration::from_millis(3500), "{elapsed:?}");
    fixture.drop().await;
}

#[tokio::test]
async fn finds_text_in_every_table() {
    let Some(fixture) = Fixture::new(
        "ig_test_find",
        "CREATE TABLE b (id int, note text, code varchar(20));
        INSERT INTO b SELECT i, 'Phiếu số ' || i, 'phiếu' FROM generate_series(1, 50) i;
        CREATE TABLE \"A \"\"x\"\"\" (id int, \"ghi chú\" text);
        INSERT INTO \"A \"\"x\"\"\" VALUES (1, 'PHIẾU'), (2, NULL);
        CREATE TABLE numbers (id int);
        CREATE TABLE parts (id int, note text) PARTITION BY RANGE (id);
        CREATE TABLE parts_low PARTITION OF parts FOR VALUES FROM (0) TO (10);
        INSERT INTO parts VALUES (1, 'phiếu');
        CREATE TABLE secret (note text);
        INSERT INTO secret VALUES ('phiếu');
        CREATE ROLE ig_test_reader LOGIN;
        GRANT SELECT ON ALL TABLES IN SCHEMA public TO ig_test_reader;
        REVOKE ALL ON secret FROM ig_test_reader",
    )
    .await
    else {
        return;
    };
    let mut login = fixture.server.login(Some(&fixture.database));
    let set_password = format!("ALTER ROLE ig_test_reader PASSWORD '{}'", login.password);
    fixture.client.batch_execute(&set_password).await.unwrap();
    login.username = "ig_test_reader".to_owned();
    let driver = open(login).await.unwrap().driver.sql().unwrap();

    let found = driver
        .find_text(&fixture.database, "public", "phiếu", 20)
        .await;
    let vacuumed = driver
        .run_table_action(
            &fixture.database,
            "public",
            &TableAction {
                action: ActionKind::Vacuum,
                tables: vec!["b".to_owned()],
                cascade: false,
            },
        )
        .await;

    let found = found.unwrap();
    let matches: Vec<_> = found
        .matches
        .iter()
        .map(|found| (found.table.as_str(), found.column.as_str(), found.count))
        .collect();
    assert_eq!(
        matches,
        [
            (r#"A "x""#, "ghi chú", 1),
            ("b", "note", 20),
            ("b", "code", 20),
            ("parts", "note", 1),
        ]
    );
    assert_eq!(found.skipped, ["secret"]);
    let refused = vacuumed.unwrap().results[0].error.clone().unwrap();
    assert!(refused.contains("permission denied"), "{refused}");
    drop(driver);
    fixture.drop().await;
}

#[tokio::test]
async fn opens_a_million_rows_in_under_100_ms() {
    let Some(fixture) = Fixture::new(
        "ig_test_million",
        "CREATE TABLE sample (id bigint PRIMARY KEY, note text, amount numeric, moment timestamptz);
        INSERT INTO sample SELECT i, 'row ' || i, i / 7.0, now() FROM generate_series(1, 1000000) i;
        ANALYZE sample",
    )
    .await
    else {
        return;
    };
    let table = fixture.table("sample");
    let search = RowSearch {
        limit: 50,
        ..everything()
    };
    let row = key(&[("id", "500000")]);

    let started = Instant::now();
    let page = fixture.driver.search_rows(table, &search).await.unwrap();
    let first_page = started.elapsed();
    let started = Instant::now();
    let count = fixture.driver.count_rows(table, &[]).await.unwrap();
    let counting = started.elapsed();
    let started = Instant::now();
    let update = change(vec![row.clone()], [("note", value("x"))]);
    let updated = fixture.update("sample", &update).await.unwrap();
    let updating = started.elapsed();

    println!("1M rows: first page {first_page:?}, count {counting:?}, update {updating:?}");
    assert_eq!((page.rows.len(), page.has_more), (50, true));
    assert_eq!((count.count, count.exact), (1_000_000, true));
    assert_eq!(updated, 1);
    assert!(first_page < Duration::from_millis(100), "{first_page:?}");
    assert!(updating < Duration::from_millis(100), "{updating:?}");
    fixture.drop().await;
}
