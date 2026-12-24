mod support;

use std::{env, process::Stdio, sync::Arc};

use async_trait::async_trait;
use bytes::Bytes;
use ig_core::{
    AppError, ByteSink, ByteSource, ErrorCode, ExportFormat, ExportRequest, ExportScope,
    ExportedTable, Filter, FilterOp, ImportProgress, RowFormat, RowImport, RowImportMode,
    SqlDriver, SqlImport, SqlImportReport, TablePath,
};
use support::Server;
use tokio::{io::AsyncWriteExt, process::Command};
use tokio_postgres::Client;

const SHOP: &str = include_str!("support/shop.sql");
const WAREHOUSE: &str = include_str!("support/warehouse.sql");
const FACTORY: &str = include_str!("support/factory.sql");
const WAREHOUSE_SCHEMA: &str = "Kho \"1\"";
const WAREHOUSE_TABLES: [&str; 14] = [
    "a_last",
    "big",
    "counted",
    "empty_columns",
    "longest",
    "m_middle",
    "product",
    "staff",
    "stock",
    "stock_moved",
    "stock_note",
    "team",
    "z_first",
    "stock_old",
];

struct Chunks(Vec<Bytes>);

impl Chunks {
    fn new(content: &[u8], size: usize) -> Self {
        Self(
            content
                .chunks(size)
                .rev()
                .map(Bytes::copy_from_slice)
                .collect(),
        )
    }
}

#[async_trait]
impl ByteSource for Chunks {
    async fn next(&mut self) -> Result<Option<Bytes>, AppError> {
        Ok(self.0.pop())
    }
}

#[derive(Default)]
struct Files(Vec<(String, Vec<u8>)>);

#[async_trait]
impl ByteSink for Files {
    async fn start_file(&mut self, table: &str) -> Result<(), AppError> {
        self.0.push((table.to_owned(), Vec::new()));
        Ok(())
    }

    async fn write(&mut self, bytes: Bytes) -> Result<(), AppError> {
        if self.0.is_empty() {
            self.0.push((String::new(), Vec::new()));
        }
        self.0.last_mut().unwrap().1.extend_from_slice(&bytes);
        Ok(())
    }
}

fn request(schema: &str, tables: &[&str], format: ExportFormat) -> ExportRequest {
    let tables = tables.iter().map(|name| ExportedTable {
        name: (*name).to_owned(),
        structure: true,
        data: true,
    });
    ExportRequest {
        scope: ExportScope {
            schema: schema.to_owned(),
            everything: false,
            tables: tables.collect(),
        },
        format,
        gzip: false,
        drop_existing: false,
        filters: Vec::new(),
    }
}

async fn export_files(
    driver: &Arc<dyn SqlDriver>,
    database: &str,
    request: &ExportRequest,
) -> Vec<(String, String)> {
    let mut files = Files::default();
    driver.export(database, request, &mut files).await.unwrap();
    let files = files.0.into_iter();
    files
        .map(|(name, content)| (name, String::from_utf8(content).unwrap()))
        .collect()
}

async fn export(driver: &Arc<dyn SqlDriver>, database: &str, request: &ExportRequest) -> String {
    export_files(driver, database, request).await.remove(0).1
}

async fn import(
    driver: &Arc<dyn SqlDriver>,
    database: &str,
    content: &[u8],
    stop_on_error: bool,
    transaction: bool,
) -> SqlImportReport {
    let options = SqlImport {
        schema: "public".to_owned(),
        stop_on_error,
        transaction,
    };
    let mut source = Chunks::new(content, 1000);
    driver
        .import_sql(database, &options, &mut source)
        .await
        .unwrap()
}

async fn import_cleanly(driver: &Arc<dyn SqlDriver>, database: &str, script: &str) {
    let report = import(driver, database, script.as_bytes(), true, false).await;
    if let Some(error) = report.errors.first() {
        let lines: Vec<_> = script.lines().skip(error.line as usize - 1).collect();
        panic!("{error:?}\n{}", lines[..lines.len().min(12)].join("\n"));
    }
}

async fn in_container(program: &[&str], input: &str) -> String {
    let container = env::var("TEST_POSTGRES_CONTAINER").unwrap();
    let mut child = Command::new("docker")
        .args(["exec", "--interactive", "--user", "postgres", &container])
        .args(program)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let input = input.to_owned();
    let writing = tokio::spawn(async move { stdin.write_all(input.as_bytes()).await });
    let output = child.wait_with_output().await.unwrap();
    let _ = writing.await.unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{program:?}: {errors}");
    String::from_utf8(output.stdout).unwrap()
}

async fn declare_inherited_columns(client: &Client) {
    let script = "UPDATE pg_attribute SET attislocal = true
        WHERE attislocal = false AND attrelid IN (SELECT inhrelid FROM pg_inherits);
        UPDATE pg_constraint SET conislocal = true
        WHERE conislocal = false AND conrelid IN (SELECT inhrelid FROM pg_inherits)";
    client.batch_execute(script).await.unwrap();
}

async fn dump(database: &str) -> String {
    let dump = in_container(&["pg_dump", "--dbname", database], "").await;
    let lines = dump.lines().filter(|line| !line.contains("restrict "));
    let lines = lines.map(|line| match line.split_once(" CONSTRAINT ") {
        Some((column, rest)) if rest.contains("_not_null NOT NULL") => {
            let end = rest.rfind("NOT NULL").unwrap();
            format!("{column} {}", &rest[end..])
        }
        _ => line.to_owned(),
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[track_caller]
fn assert_same_dump(actual: &str, expected: &str) {
    let mut missing: Vec<_> = expected.lines().collect();
    let mut extra = Vec::new();
    for line in actual.lines() {
        match missing.iter().position(|other| *other == line) {
            Some(index) => drop(missing.remove(index)),
            None => extra.push(line),
        }
    }
    let show = |lines: &[&str]| {
        lines
            .iter()
            .take(60)
            .copied()
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert!(
        missing.is_empty() && extra.is_empty(),
        "missing:\n{}\n\nextra:\n{}",
        show(&missing),
        show(&extra)
    );
}

async fn count(client: &Client, sql: &str) -> i64 {
    client.query_one(sql, &[]).await.unwrap().get(0)
}

#[tokio::test]
async fn moves_a_schema_into_an_empty_database() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let [source, copy, by_psql] = ["ig_dump_source", "ig_dump_copy", "ig_dump_psql"];
    let client = server.create_database(source).await;
    client.batch_execute(WAREHOUSE).await.unwrap();
    declare_inherited_columns(&client).await;
    let target = server.create_database(copy).await;
    server.create_database(by_psql).await;
    let driver = server.driver(source).await;
    let expected = dump(source).await;

    let mut request = request(WAREHOUSE_SCHEMA, &WAREHOUSE_TABLES, ExportFormat::Sql);
    let script = export(&driver, source, &request).await;
    import_cleanly(&driver, copy, &script).await;
    assert_same_dump(&dump(copy).await, &expected);
    assert_eq!(export(&driver, copy, &request).await, script);

    let psql = ["psql", "--no-psqlrc", "--set", "ON_ERROR_STOP=1", by_psql];
    in_container(&psql, &script).await;
    assert_same_dump(&dump(by_psql).await, &expected);

    request.drop_existing = true;
    let script = export(&driver, source, &request).await;
    let change = "DELETE FROM \"Kho \"\"1\"\"\".big;
        ALTER TABLE \"Kho \"\"1\"\"\".team ADD extra int";
    for _ in 0..2 {
        target.batch_execute(change).await.unwrap();
        import_cleanly(&driver, copy, &script).await;
    }
    assert_same_dump(&dump(copy).await, &expected);

    for database in [source, copy, by_psql] {
        server.drop_database(database).await;
    }
}

#[tokio::test]
async fn moves_everything_in_a_schema() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let [source, copy, by_psql] = ["ig_all_source", "ig_all_copy", "ig_all_psql"];
    let client = server.create_database(source).await;
    client.batch_execute(FACTORY).await.unwrap();
    let target = server.create_database(copy).await;
    server.create_database(by_psql).await;
    let driver = server.driver(source).await;
    let expected = dump(source).await;
    let mut request = request("Xưởng", &[], ExportFormat::Sql);
    request.scope.everything = true;

    let script = export(&driver, source, &request).await;
    import_cleanly(&driver, copy, &script).await;
    assert_same_dump(&dump(copy).await, &expected);
    let psql = ["psql", "--no-psqlrc", "--set", "ON_ERROR_STOP=1", by_psql];
    in_container(&psql, &script).await;
    assert_same_dump(&dump(by_psql).await, &expected);
    let left_out: Vec<_> = script.lines().filter(|l| l.starts_with("-- Not")).collect();
    assert_eq!(left_out.len(), 1, "{left_out:?}");

    request.drop_existing = true;
    let change = "DROP SEQUENCE \"Xưởng\".untouched; DELETE FROM \"Xưởng\".a_machine";
    target.batch_execute(change).await.unwrap();
    let script = export(&driver, source, &request).await;
    import_cleanly(&driver, copy, &script).await;
    assert_same_dump(&dump(copy).await, &expected);

    client
        .batch_execute(
            r#"CREATE EXTENSION pg_trgm WITH SCHEMA public;
            SET search_path TO "Xưởng";
            CREATE RULE "bỏ
qua" AS ON DELETE TO z_part DO INSTEAD NOTHING;
            ALTER TABLE z_part ENABLE ROW LEVEL SECURITY;
            CREATE POLICY own ON z_part USING (true);
            CREATE STATISTICS linked ON id, name FROM z_part;
            CREATE OPERATOR === (FUNCTION = texteq, LEFTARG = text, RIGHTARG = text);
            CREATE CAST (int AS pair) WITH INOUT"#,
        )
        .await
        .unwrap();
    let script = export(&driver, source, &request).await;
    let left_out: Vec<_> = script
        .lines()
        .map_while(|line| line.strip_prefix("-- Not exported: "))
        .collect();
    assert_eq!(
        left_out[1..],
        [
            "cast (integer AS \"Xưởng\".pair)",
            "extension pg_trgm, functions may need it",
            "operator \"Xưởng\".===(pg_catalog.text,pg_catalog.text)",
            "policy own on \"Xưởng\".z_part",
            "row security of table \"Xưởng\".z_part",
            "rule \"bỏ qua\" on \"Xưởng\".z_part",
            "statistics object \"Xưởng\".linked",
        ]
    );

    request.format = ExportFormat::Csv;
    let files = export_files(&driver, source, &request).await;
    let names: Vec<_> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["a_machine", "z_part"]);
    request.scope.schema = "missing".to_owned();
    let error = driver
        .export(source, &request, &mut Files::default())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::TableNotFound);
    for database in [source, copy, by_psql] {
        server.drop_database(database).await;
    }
}

#[tokio::test]
async fn moves_every_kind_of_table() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let [source, copy] = ["ig_dump_shop", "ig_dump_shop_copy"];
    let client = server.create_database(source).await;
    client.batch_execute(SHOP).await.unwrap();
    declare_inherited_columns(&client).await;
    server.create_database(copy).await;
    let driver = server.driver(source).await;
    let parts: [(&str, &[&str]); 3] = [
        (
            "public",
            &[
                "customer",
                "standalone",
                "remote",
                "counted",
                "derived",
                "base",
                "left_side",
                "right_side",
            ],
        ),
        ("Bán hàng", &["order \"item\"", "sale"]),
        ("public", &["item_copy", "item_view"]),
    ];
    for (schema, tables) in parts {
        let script = export(&driver, source, &request(schema, tables, ExportFormat::Sql)).await;
        import_cleanly(&driver, copy, &script).await;
    }
    assert_same_dump(&dump(copy).await, &dump(source).await);
    server.drop_database(source).await;
    server.drop_database(copy).await;
}

#[tokio::test]
async fn writes_rows_in_other_formats() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "ig_export_rows";
    let client = server.create_database(database).await;
    client
        .batch_execute(
            r#"CREATE TABLE "a/b" (r int, "tên, ""x""" text, j json, b bytea);
            INSERT INTO "a/b" VALUES (1, E'dòng\n"hai"\t,', E'{\n "k": "\\u0001"}', '\x00ff'),
                (2, NULL, NULL, NULL), (3, '', 'null', '');
            CREATE TABLE none (id int);
            CREATE VIEW seen AS SELECT r FROM "a/b""#,
        )
        .await
        .unwrap();
    let driver = server.driver(database).await;
    let mut wanted = request("public", &["a/b", "none", "seen"], ExportFormat::Csv);

    let files = export_files(&driver, database, &wanted).await;
    let csv = "r,\"tên, \"\"x\"\"\",j,b\n1,\"dòng\n\"\"hai\"\"\t,\",\"{\n \"\"k\"\": \"\"\\u0001\"\"}\",\\x00ff\n\
        2,,,\n3,\"\",null,\\x\n";
    let expected = [("a/b", csv), ("none", "id\n"), ("seen", "r\n1\n2\n3\n")];
    let expected = expected.map(|(name, content)| (name.to_owned(), content.to_owned()));
    assert_eq!(files, expected);

    wanted.format = ExportFormat::Json;
    let files = export_files(&driver, database, &wanted).await;
    assert_eq!(files[1].1, "[]\n");
    let rows: serde_json::Value = serde_json::from_str(&files[0].1).unwrap();
    assert_eq!(rows[0]["tên, \"x\""], "dòng\n\"hai\"\t,");
    assert_eq!(rows[0]["j"]["k"], "\u{1}");
    assert_eq!(rows[1]["b"], serde_json::Value::Null);
    assert_eq!(rows.as_array().unwrap().len(), 3);

    wanted.scope.tables.truncate(1);
    wanted.format = ExportFormat::Tsv;
    wanted.filters = vec![Filter {
        column: Some("tên, \"x\"".to_owned()),
        op: FilterOp::Contains,
        value: Some("'HAI".to_owned()),
    }];
    let tsv = export(&driver, database, &wanted).await;
    assert_eq!(tsv, "r\t\"tên, \"\"x\"\"\"\tj\tb\n");
    wanted.filters[0].value = Some("hai".to_owned());
    let tsv = export(&driver, database, &wanted).await;
    assert!(tsv.contains("\n1\t\"dòng"), "{tsv}");
    wanted.format = ExportFormat::Sql;
    let sql = export(&driver, database, &wanted).await;
    assert!(
        sql.contains("\n1\tdòng\\n") && !sql.contains("\n2\t"),
        "{sql}"
    );
    assert!(sql.starts_with("-- Only the filtered rows\n"), "{sql}");

    wanted.scope.tables[0].data = false;
    wanted.filters.clear();
    let sql = export(&driver, database, &wanted).await;
    assert!(
        sql.contains("CREATE TABLE") && !sql.contains("COPY"),
        "{sql}"
    );
    wanted.scope.tables[0].data = true;
    wanted.scope.tables[0].structure = false;
    let sql = export(&driver, database, &wanted).await;
    assert!(
        !sql.contains("CREATE TABLE") && sql.contains("COPY"),
        "{sql}"
    );

    wanted.scope.tables[0].name = "missing".to_owned();
    let mut files = Files::default();
    let error = driver
        .export(database, &wanted, &mut files)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::TableNotFound);
    assert!(files.0.is_empty());
    server.drop_database(database).await;
}

#[tokio::test]
async fn keeps_replaced_tables_in_their_publications() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "ig_export_publications";
    let client = server.create_database(database).await;
    client
        .batch_execute(
            r#"CREATE TABLE "đơn ""1""" (id int PRIMARY KEY, "Tên" text, note text);
            CREATE TABLE heir () INHERITS ("đơn ""1""");
            CREATE TABLE part (id int) PARTITION BY RANGE (id);
            CREATE TABLE part_1 PARTITION OF part FOR VALUES FROM (0) TO (9);
            CREATE TABLE other (id int);
            CREATE PUBLICATION "tin $create$ 1" FOR TABLE ONLY "đơn ""1""" (id, "Tên")
                WHERE (id > 5 AND "Tên" <> 'x'), part_1, other;
            CREATE PUBLICATION whole FOR TABLE ONLY "đơn ""1""", part;
            CREATE PUBLICATION by_schema FOR TABLES IN SCHEMA public;
            CREATE PUBLICATION by_all FOR ALL TABLES"#,
        )
        .await
        .unwrap();
    let members = "SELECT string_agg(concat_ws('|', p.pubname, r.prrelid::regclass, r.prattrs,
            pg_get_expr(r.prqual, r.prrelid)), E'\n' ORDER BY p.pubname, r.prrelid::regclass::text)
        FROM pg_publication_rel r JOIN pg_publication p ON p.oid = r.prpubid";
    let read = async || -> String { client.query_one(members, &[]).await.unwrap().get(0) };
    let before = read().await;
    assert_eq!(before.lines().count(), 5, "{before}");
    let driver = server.driver(database).await;
    let mut wanted = request("public", &["đơn \"1\"", "heir", "part"], ExportFormat::Sql);

    let script = export(&driver, database, &wanted).await;
    let left_out: Vec<_> = script
        .lines()
        .filter_map(|line| line.strip_prefix("-- Not exported: publication "))
        .collect();
    let expected = [
        "\"tin $create$ 1\" of table public.\"đơn \"\"1\"\"\"",
        "\"tin $create$ 1\" of table public.part_1",
        "whole of table public.\"đơn \"\"1\"\"\"",
        "whole of table public.part",
    ];
    assert_eq!(left_out, expected, "{script}");
    assert!(!script.contains("ALTER PUBLICATION"));

    wanted.drop_existing = true;
    let script = export(&driver, database, &wanted).await;
    assert!(!script.contains("-- Not exported: publication"), "{script}");
    import_cleanly(&driver, database, &script).await;
    assert_eq!(read().await, before);

    let empty = "ig_export_unpublished";
    server.create_database(empty).await;
    import_cleanly(&driver, empty, &script).await;
    for database in [database, empty] {
        server.drop_database(database).await;
    }
}

#[tokio::test]
async fn keeps_one_snapshot_and_refuses_hidden_rows() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "ig_export_snapshot";
    let client = server.create_database(database).await;
    client
        .batch_execute(
            "CREATE TABLE first (id int, body text);
            INSERT INTO first SELECT n, repeat(md5(n::text), 100) FROM generate_series(1, 9000) n;
            CREATE TABLE second (id int); INSERT INTO second VALUES (1)",
        )
        .await
        .unwrap();
    struct Changing<'a> {
        client: &'a Client,
        is_changed: bool,
        text: Vec<u8>,
    }
    #[async_trait]
    impl ByteSink for Changing<'_> {
        async fn start_file(&mut self, _: &str) -> Result<(), AppError> {
            Ok(())
        }
        async fn write(&mut self, bytes: Bytes) -> Result<(), AppError> {
            if !self.is_changed {
                let change = "INSERT INTO second VALUES (2); DELETE FROM first";
                self.client.batch_execute(change).await.unwrap();
                self.is_changed = true;
            }
            self.text.extend_from_slice(&bytes);
            Ok(())
        }
    }
    let driver = server.driver(database).await;
    let wanted = request("public", &["first", "second"], ExportFormat::Sql);
    let mut sink = Changing {
        client: &client,
        is_changed: false,
        text: Vec::new(),
    };
    driver.export(database, &wanted, &mut sink).await.unwrap();
    let text = String::from_utf8(sink.text).unwrap();
    assert!(text.contains("\n9000\t"));
    assert!(text.contains("COPY public.second (id) FROM stdin;\n1\n\\.\n"));

    server
        .admin
        .batch_execute("DROP ROLE IF EXISTS ig_reader; CREATE ROLE ig_reader LOGIN PASSWORD 'r'")
        .await
        .unwrap();
    client
        .batch_execute(
            "GRANT SELECT ON second TO ig_reader; ALTER TABLE second ENABLE ROW LEVEL SECURITY",
        )
        .await
        .unwrap();
    let mut login = server.login(Some(database));
    login.username = "ig_reader".to_owned();
    login.password = "r".to_owned();
    let reader = support::open(login).await.unwrap().driver.sql().unwrap();
    use ExportFormat::{Csv, Json, Sql, Tsv};
    for format in [Sql, Csv, Tsv, Json] {
        let wanted = request("public", &["second"], format);
        let result = reader
            .export(database, &wanted, &mut Files::default())
            .await;
        let error = result.expect_err(&format!("{format:?}"));
        assert!(error.message.unwrap().contains("row-level security"));
    }
    server.drop_database(database).await;
    server
        .admin
        .batch_execute("DROP ROLE ig_reader")
        .await
        .unwrap();
}

#[tokio::test]
async fn reports_failed_statements_of_a_script() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "ig_import_script";
    let client = server.create_database(database).await;
    let driver = server.driver(database).await;
    let script = "\u{feff}\\restrict abc\nCREATE TABLE t (id int PRIMARY KEY);\n\n-- hai\n\
        INSERT INTO t VALUES (1), (1);\nCOPY missing FROM stdin;\n1\n2\n\\.\n\
        COPY t (id) FROM stdin;\n5\n6\n\\.\nCOPY t FROM stdin;\n7\nx\n\\.\n\\connect other\n\
        INSERT INTO t VALUES (9);\n";

    let report = import(&driver, database, script.as_bytes(), false, false).await;
    let places: Vec<_> = report
        .errors
        .iter()
        .map(|e| (e.statement, e.line))
        .collect();
    assert_eq!((report.statements, report.failed), (7, 4));
    assert_eq!(places, [(2, 5), (3, 6), (5, 14), (6, 18)]);
    assert_eq!(
        report.errors[1].message,
        "relation \"missing\" does not exist"
    );
    assert!(
        report.errors[2]
            .message
            .contains("COPY t, line 2, column id: \"x\"")
    );
    assert_eq!(count(&client, "SELECT sum(id) FROM t").await, 20);

    client.batch_execute("DROP TABLE t").await.unwrap();
    let report = import(&driver, database, script.as_bytes(), true, false).await;
    assert_eq!((report.statements, report.failed), (2, 1));
    assert_eq!(count(&client, "SELECT count(*) FROM t").await, 0);
    client.batch_execute("DROP TABLE t").await.unwrap();

    let report = import(&driver, database, script.as_bytes(), false, true).await;
    assert_eq!((report.statements, report.failed), (2, 1));
    let is_there = "SELECT count(*) FROM pg_class WHERE relname = 't'";
    assert_eq!(count(&client, is_there).await, 0);

    let many = "SELECT x;".repeat(150);
    let report = import(&driver, database, many.as_bytes(), false, false).await;
    assert_eq!((report.failed, report.errors.len()), (150, 100));

    let options = SqlImport {
        schema: "public".to_owned(),
        stop_on_error: true,
        transaction: true,
    };
    let mut source = Chunks::new(b"CREATE TABLE t (id int);\nSELECT '\xff\xfe';", 7);
    let error = driver
        .import_sql(database, &options, &mut source)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ImportUnreadable);
    assert!(error.message.unwrap().starts_with("line 2:"));
    server.drop_database(database).await;
}

#[tokio::test]
async fn keeps_one_transaction_whatever_the_file_says() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "ig_import_control";
    let client = server.create_database(database).await;
    let driver = server.driver(database).await;
    client
        .batch_execute("CREATE TABLE t (id int PRIMARY KEY)")
        .await
        .unwrap();
    let count = async || count(&client, "SELECT count(*) FROM t").await;

    for script in [
        "BEGIN; INSERT INTO t VALUES (1); COMMIT; INSERT INTO t VALUES (1);",
        "START TRANSACTION; COPY t FROM stdin;\n1\n\\.\nEND AND CHAIN; SELECT 1 / 0;",
        "INSERT INTO t VALUES (1); COMMIT AND CHAIN; SELECT 1 / 0;",
        "INSERT INTO t VALUES (1); ROLLBACK; INSERT INTO t VALUES (2);",
        "INSERT INTO t VALUES (1); ABORT; INSERT INTO t VALUES (2);",
        "INSERT INTO t VALUES (1); PREPARE TRANSACTION 'x'; INSERT INTO t VALUES (2);",
    ] {
        let report = import(&driver, database, script.as_bytes(), false, true).await;
        assert_eq!(report.failed, 1, "{script}");
        assert_eq!(count().await, 0, "{script}");
    }

    let script = "BEGIN; INSERT INTO t VALUES (1); SAVEPOINT a; INSERT INTO t VALUES (2);
        ROLLBACK TO a; RELEASE a; COMMIT; INSERT INTO t VALUES (3);";
    let report = import(&driver, database, script.as_bytes(), true, true).await;
    assert_eq!((report.statements, report.failed), (8, 0));
    assert_eq!(count().await, 2);
    server.drop_database(database).await;
}

#[tokio::test]
async fn an_unfinished_file_is_not_a_success() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "ig_import_unfinished";
    let client = server.create_database(database).await;
    let driver = server.driver(database).await;
    client
        .batch_execute("CREATE TABLE t (id int PRIMARY KEY)")
        .await
        .unwrap();
    let count = async || count(&client, "SELECT count(*) FROM t").await;

    for script in [
        "BEGIN; INSERT INTO t VALUES (1);",
        "BEGIN; INSERT INTO t VALUES (1); COMMIT AND CHAIN; INSERT INTO t VALUES (2);",
    ] {
        client.batch_execute("TRUNCATE t").await.unwrap();
        let report = import(&driver, database, script.as_bytes(), true, false).await;
        assert_eq!(report.failed, 1, "{script}");
        let message = &report.errors[0].message;
        assert!(message.contains("ends inside a transaction"), "{message}");
        assert_eq!(count().await, script.matches("COMMIT").count() as i64);
    }

    for (script, transaction) in [
        ("COPY t FROM stdin;\n5\n6\n", false),
        ("COPY t FROM stdin;\n5\n6", false),
        ("COPY t FROM stdin;", false),
        ("COPY t FROM stdin;\n5\n6\n", true),
    ] {
        client.batch_execute("TRUNCATE t").await.unwrap();
        let report = import(&driver, database, script.as_bytes(), false, transaction).await;
        assert_eq!((report.statements, report.failed), (1, 1), "{script}");
        let message = &report.errors[0].message;
        assert!(message.contains("no end"), "{message}");
        assert_eq!(count().await, 0, "{script}");
    }
    server.drop_database(database).await;
}

#[tokio::test]
async fn an_undone_part_of_a_file_is_an_error() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "ig_import_undone";
    let client = server.create_database(database).await;
    let driver = server.driver(database).await;
    client
        .batch_execute("CREATE TABLE t (id int PRIMARY KEY)")
        .await
        .unwrap();

    for (script, failed, stored) in [
        (
            "BEGIN; INSERT INTO t VALUES (1); ROLLBACK; INSERT INTO t VALUES (2);",
            1,
            1,
        ),
        ("BEGIN; INSERT INTO t VALUES (1); ABORT;", 1, 0),
        (
            "BEGIN; INSERT INTO t VALUES (1); ROLLBACK AND CHAIN; INSERT INTO t VALUES (2); COMMIT;",
            1,
            1,
        ),
        (
            "BEGIN; INSERT INTO t VALUES (1); COMMIT AND CHAIN; INSERT INTO t VALUES (2); ROLLBACK;",
            1,
            1,
        ),
        (
            "BEGIN; INSERT INTO t VALUES (1); SAVEPOINT a; INSERT INTO t VALUES (2);
            ROLLBACK TO a; ROLLBACK WORK TO SAVEPOINT a; COMMIT;",
            0,
            1,
        ),
        ("INSERT INTO t VALUES (1); ROLLBACK;", 0, 1),
    ] {
        client.batch_execute("TRUNCATE t").await.unwrap();
        let report = import(&driver, database, script.as_bytes(), false, false).await;
        assert_eq!(report.failed, failed, "{script}");
        for error in &report.errors {
            assert!(error.message.contains("changes were undone"), "{script}");
        }
        let count = count(&client, "SELECT count(*) FROM t").await;
        assert_eq!(count, stored, "{script}");
    }
    let script = b"BEGIN; INSERT INTO t VALUES (8); ROLLBACK; INSERT INTO t VALUES (9);";
    let report = import(&driver, database, script, true, false).await;
    assert_eq!((report.statements, report.failed), (3, 1));
    server.drop_database(database).await;
}

struct CutOff(Chunks);

#[async_trait]
impl ByteSource for CutOff {
    async fn next(&mut self) -> Result<Option<Bytes>, AppError> {
        match self.0.next().await? {
            None => Err(ErrorCode::ImportUnreadable.into()),
            chunk => Ok(chunk),
        }
    }
}

#[tokio::test]
async fn tells_how_far_an_unreadable_file_came() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "ig_import_progress";
    let client = server.create_database(database).await;
    let driver = server.driver(database).await;

    for (script, transaction, statements, saved) in [
        ("CREATE TABLE t (id int); INSERT INTO t ", false, 1, 1),
        ("SELECT 1; SELECT 1 / 0; SELECT 2;", false, 3, 2),
        ("SELECT 1; SELECT 2;", true, 2, 0),
        ("SELECT 1; BEGIN; SELECT 2;", false, 3, 1),
        ("BEGIN; SELECT 1; COMMIT; BEGIN; SELECT 2;", false, 5, 3),
        ("BEGIN; SELECT 1; COMMIT AND CHAIN; SELECT 2;", false, 4, 3),
        (
            "SELECT 1; BEGIN; SELECT 1; ROLLBACK; SELECT 2;",
            false,
            5,
            2,
        ),
        ("BEGIN; SELECT 1 / 0; COMMIT; SELECT 2;", false, 4, 1),
        ("COPY u FROM stdin;\n1\n", false, 0, 0),
        ("SELECT 1; SELECT '\u{fffd}';", false, 1, 1),
    ] {
        client
            .batch_execute("DROP TABLE IF EXISTS t, u; CREATE TABLE u (id int)")
            .await
            .unwrap();
        let options = SqlImport {
            schema: "public".to_owned(),
            stop_on_error: false,
            transaction,
        };
        let content = script.replace('\u{fffd}', "\0");
        let mut source = CutOff(Chunks::new(content.as_bytes(), 7));
        let error = driver
            .import_sql(database, &options, &mut source)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::ImportUnreadable, "{script}");
        let expected = ImportProgress { statements, saved };
        assert_eq!(error.progress.as_deref(), Some(&expected), "{script}");
        assert_eq!(count(&client, "SELECT count(*) FROM u").await, 0);
    }
    server.drop_database(database).await;
}

#[tokio::test]
async fn loads_rows_into_a_table() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "ig_import_rows";
    let client = server.create_database(database).await;
    client
        .batch_execute(
            "CREATE TABLE \"món\" (id int GENERATED ALWAYS AS IDENTITY, \"tên \"\"x\"\"\" text,
                qty int DEFAULT 7, twice int GENERATED ALWAYS AS (qty * 2) STORED,
                PRIMARY KEY (id));
            CREATE TABLE keyless (id int)",
        )
        .await
        .unwrap();
    let driver = server.driver(database).await;
    let load = async |table: &str, content: &str, format, header, mode| {
        let path = TablePath {
            database,
            schema: "public",
            table,
        };
        let options = RowImport {
            format,
            header,
            mode,
        };
        let mut source = Chunks::new(content.as_bytes(), 5);
        let loaded = driver.import_rows(path, &options, &mut source).await;
        loaded.map(|loaded| loaded.rows)
    };
    let rows =
        "SELECT string_agg(concat_ws('|', id, coalesce(\"tên \"\"x\"\"\", 'NULL'), qty, twice),
        ' ' ORDER BY id) FROM \"món\"";
    let content = async || {
        client
            .query_one(rows, &[])
            .await
            .unwrap()
            .get::<_, String>(0)
    };
    use {RowFormat::*, RowImportMode::*};

    let csv = "\u{feff}\"tên \"\"x\"\"\",id\r\n\"a\nb\",1\r\n,2\r\n\"\",3\r\n";
    assert_eq!(load("món", csv, Csv, true, Insert).await, Ok(3));
    assert_eq!(content().await, "1|a\nb|7|14 2|NULL|7|14 3||7|14");

    let csv = "id,\"tên \"\"x\"\"\",qty,twice\n3,c,1,99\n4,d,2,99\n";
    assert_eq!(load("món", csv, Csv, true, Upsert).await, Ok(2));
    assert_eq!(content().await, "1|a\nb|7|14 2|NULL|7|14 3|c|1|2 4|d|2|4");

    let tsv = "5\te,e\t3\t0\n";
    assert_eq!(load("món", tsv, Tsv, false, Insert).await, Ok(1));
    assert_eq!(load("món", "id\n5\n", Csv, true, Upsert).await, Ok(0));
    assert_eq!(load("món", "", Csv, true, Insert).await, Ok(0));
    let before = content().await;

    let refused = [
        ("món", "id\n6\n1\n", Insert, "Key (id)=(1) already exists."),
        (
            "món",
            "id,qty\n6,1\n7,x\n",
            Insert,
            "line 3, column qty: \"x\"",
        ),
        (
            "món",
            "id,nope\n6,1\n",
            Insert,
            "column \"nope\" does not exist",
        ),
        ("món", "qty\n6\n", Upsert, "the file has no column \"id\""),
        (
            "món",
            "id,qty\n6,1\n6,2\n",
            Upsert,
            "cannot affect row a second time",
        ),
    ];
    for (table, content, mode, expected) in refused {
        let error = load(table, content, Csv, true, mode).await.unwrap_err();
        let message = error.message.unwrap();
        assert!(message.contains(expected), "{message}");
    }
    assert_eq!(content().await, before);
    let error = load("keyless", "id\n1\n", Csv, true, Upsert).await;
    assert_eq!(error.unwrap_err().code, ErrorCode::RowNoKey);
    let error = load("missing", "id\n1\n", Csv, true, Insert).await;
    assert_eq!(error.unwrap_err().code, ErrorCode::TableNotFound);

    let marks = "CREATE TABLE one (a text);
        CREATE TABLE two (a text, b text);
        INSERT INTO one VALUES ('x'), (E'\\\\.'), ('y');
        INSERT INTO two VALUES (E'\\\\.', E'\\\\.'), ('x', E'\\\\.'), (E'\\\\.', 'y'), (E'p\n\\\\.\nq', 'z')";
    client.batch_execute(marks).await.unwrap();
    for (table, rows) in [("one", 3), ("two", 4)] {
        for (export_format, format) in [(ExportFormat::Csv, Csv), (ExportFormat::Tsv, Tsv)] {
            let wanted = request("public", &[table], export_format);
            let files = export_files(&driver, database, &wanted).await;
            let sql = format!("SELECT string_agg(t::text, ' ' ORDER BY t::text) FROM {table} t");
            let before: String = client.query_one(&sql, &[]).await.unwrap().get(0);
            let empty = format!("TRUNCATE {table}");
            client.batch_execute(&empty).await.unwrap();
            assert_eq!(
                load(table, &files[0].1, format, true, Insert).await,
                Ok(rows)
            );
            let after: String = client.query_one(&sql, &[]).await.unwrap().get(0);
            assert_eq!(after, before);
        }
    }
    let written_here = "a\nx\n\"\\.\"\ny\n";
    assert_eq!(load("one", written_here, Csv, true, Insert).await, Ok(3));
    server.drop_database(database).await;
}
