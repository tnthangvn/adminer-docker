use std::sync::Arc;

use async_trait::async_trait;
use bytes::Bytes;
use ig_core::{
    AppError, ByteSink, ByteSource, ErrorCode, ExportFormat, ExportRequest, ExportScope,
    ExportedTable, Filter, FilterOp, ImportProgress, RowFormat, RowImport, RowImportMode,
    SqlDriver, SqlImport, SqlImportReport,
};
use ig_drivers::Login;
use mysql_async::{Conn, prelude::Queryable};

use crate::support::{
    Fixture, NOT_UNDONE, SHOP, admin, dump, is_mariadb, login, open, run_with_client, single,
};

const FACTORY: &str = include_str!("factory.sql");
const SEQUENCES: &str = "CREATE SEQUENCE `sổ` START WITH 100 INCREMENT BY 10;
    SELECT nextval(`sổ`); SELECT nextval(`sổ`);
    CREATE SEQUENCE unused START WITH 7;
    CREATE TABLE numbered (id int DEFAULT nextval(`sổ`) PRIMARY KEY, name varchar(9));
    INSERT INTO numbered (name) VALUES ('a')";

struct Chunks(Vec<Bytes>);

impl Chunks {
    fn new(content: &[u8], size: usize) -> Self {
        let chunks = content.chunks(size).rev();
        Self(chunks.map(Bytes::copy_from_slice).collect())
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

fn request(tables: &[&str], format: ExportFormat) -> ExportRequest {
    let exported = tables.iter().map(|name| ExportedTable {
        name: (*name).to_owned(),
        structure: true,
        data: true,
    });
    ExportRequest {
        scope: ExportScope {
            schema: "-".to_owned(),
            whole_database: false,
            everything: tables.is_empty(),
            tables: exported.collect(),
        },
        format,
        gzip: false,
        drop_existing: false,
        filters: Vec::new(),
    }
}

async fn export_files(fixture: &Fixture, request: &ExportRequest) -> Vec<(String, String)> {
    let mut files = Files::default();
    let exported = fixture
        .driver
        .export(&fixture.database, request, &mut files)
        .await;
    exported.unwrap();
    let files = files.0.into_iter();
    files
        .map(|(name, content)| (name, String::from_utf8(content).unwrap()))
        .collect()
}

async fn export(fixture: &Fixture, request: &ExportRequest) -> String {
    export_files(fixture, request).await.remove(0).1
}

async fn import(
    driver: &Arc<dyn SqlDriver>,
    database: &str,
    content: &[u8],
    stop_on_error: bool,
    transaction: bool,
) -> SqlImportReport {
    let options = SqlImport {
        schema: "-".to_owned(),
        stop_on_error,
        transaction,
        replace: false,
    };
    let mut source = Chunks::new(content, 1000);
    let report = driver.import_sql(database, &options, &mut source).await;
    report.unwrap()
}

async fn import_cleanly(driver: &Arc<dyn SqlDriver>, database: &str, script: &str) {
    let report = import(driver, database, script.as_bytes(), true, false).await;
    if let Some(error) = report.errors.first() {
        let lines: Vec<_> = script.lines().skip(error.line as usize - 1).collect();
        panic!("{error:?}\n{}", lines[..lines.len().min(12)].join("\n"));
    }
}

async fn create(admin: &mut Conn, database: &str) {
    let create = format!("DROP DATABASE IF EXISTS {database}; CREATE DATABASE {database}");
    admin.query_drop(create).await.unwrap();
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
    assert!(
        missing.is_empty() && extra.is_empty(),
        "missing:\n{}\n\nextra:\n{}",
        missing.join("\n"),
        extra.join("\n")
    );
}

async fn move_everything(source: &str, setup: &str) {
    let Some(mut fixture) = Fixture::new(source, setup).await else {
        return;
    };
    let is_factory = setup == FACTORY;
    if is_mariadb() && is_factory {
        fixture.run(SEQUENCES).await;
    }
    let [copy, by_client] = ["copy", "client"].map(|suffix| format!("{source}_{suffix}"));
    create(&mut fixture.admin, &copy).await;
    create(&mut fixture.admin, &by_client).await;
    let expected = dump(source).await;

    let mut wanted = request(&[], ExportFormat::Sql);
    let script = export(&fixture, &wanted).await;
    import_cleanly(&fixture.driver, &copy, &script).await;
    assert_same_dump(&dump(&copy).await, &expected);
    let again = Fixture {
        database: copy.clone(),
        admin: admin().await.unwrap(),
        driver: fixture.driver.clone(),
    };
    assert_same_dump(&export(&again, &wanted).await, &script);
    run_with_client(&by_client, &script).await;
    assert_same_dump(&dump(&by_client).await, &expected);

    wanted.drop_existing = true;
    let script = export(&fixture, &wanted).await;
    if is_factory {
        let change = format!("DELETE FROM {copy}.log; ALTER TABLE {copy}.z_values ADD extra int");
        fixture.run(&change).await;
    }
    import_cleanly(&fixture.driver, &copy, &script).await;
    assert_same_dump(&dump(&copy).await, &expected);
    import_cleanly(&fixture.driver, &by_client, &dump(source).await).await;

    if is_factory {
        let sum = |database: &str| format!("SELECT count(*) FROM {database}.a_first");
        let count = fixture.single(&sum(source)).await;
        assert_eq!(fixture.single(&sum(&copy)).await, count);
        if is_mariadb() {
            let next = format!("SELECT nextval({copy}.`sổ`)");
            assert!(fixture.single(&next).await.parse::<i64>().unwrap() > 120);
        }
    }
    for database in [copy, by_client] {
        fixture.run(&format!("DROP DATABASE {database}")).await;
    }
    fixture.drop().await;
}

#[tokio::test]
async fn moves_everything_in_a_database() {
    move_everything("ig_factory", FACTORY).await;
}

#[tokio::test]
async fn moves_every_kind_of_table() {
    move_everything("ig_shop", SHOP).await;
}

#[tokio::test]
async fn names_what_is_left_out() {
    let setup = "CREATE TABLE t (id int); CREATE VIEW broken AS SELECT id FROM t;
        CREATE VIEW kept AS SELECT 1 AS one; ALTER TABLE t RENAME COLUMN id TO other;
        CREATE PROCEDURE hidden() SELECT 'secret'";
    let Some(mut fixture) = Fixture::new("ig_left_out", setup).await else {
        return;
    };
    let mut wanted = request(&[], ExportFormat::Sql);

    let script = export(&fixture, &wanted).await;
    let left_out: Vec<_> = script
        .lines()
        .map_while(|line| line.strip_prefix("-- Not exported: "))
        .collect();
    assert_eq!(
        left_out,
        [
            "definers, privileges, settings of the database",
            "view `broken`, it reads something that is missing"
        ]
    );
    assert!(script.contains("VIEW `kept`") && script.contains("PROCEDURE `hidden`"));

    wanted.format = ExportFormat::Csv;
    let files = export_files(&fixture, &wanted).await;
    let names: Vec<_> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["t"]);

    fixture
        .run(
            "DROP USER IF EXISTS ig_reader; CREATE USER ig_reader IDENTIFIED BY 'r';
            GRANT SELECT, SHOW VIEW, EXECUTE ON ig_left_out.* TO ig_reader",
        )
        .await;
    let mut login = crate::support::login(Some("ig_left_out"));
    login.username = "ig_reader".to_owned();
    login.password = "r".to_owned();
    let session = crate::support::open(login).await.unwrap();
    let reader = Fixture {
        database: "ig_left_out".to_owned(),
        admin: admin().await.unwrap(),
        driver: session.driver.sql().unwrap(),
    };
    wanted.format = ExportFormat::Sql;
    let script = export(&reader, &wanted).await;
    assert!(
        script.contains(
            "-- Not exported: procedure `hidden`, this account may not read its definition\n"
        ),
        "{script}"
    );
    assert!(!script.contains("secret"));
    fixture.run("DROP USER ig_reader").await;
    fixture.drop().await;
}

fn left_out(script: &str) -> Vec<&str> {
    let lines = script.lines();
    lines
        .map_while(|line| line.strip_prefix("-- Not exported: "))
        .skip(1)
        .collect()
}

#[tokio::test]
async fn loses_nothing_when_a_database_replaces_itself() {
    let setup = "CREATE TABLE t (id int PRIMARY KEY); INSERT INTO t VALUES (1), (2);
        CREATE TABLE lost (id int); CREATE TRIGGER touch BEFORE INSERT ON t FOR EACH ROW SET @a = 1;
        CREATE VIEW broken AS SELECT id FROM lost; DROP TABLE lost;
        CREATE VIEW plain AS SELECT id FROM t;
        DROP USER IF EXISTS ig_gone; CREATE USER ig_gone IDENTIFIED BY 'r';
        GRANT ALL ON ig_replace.* TO ig_gone;
        CREATE DEFINER = ig_gone VIEW orphan AS SELECT id FROM t;
        CREATE DEFINER = ig_gone VIEW orphan_broken AS SELECT id FROM t;
        CREATE DEFINER = ig_gone PROCEDURE hidden_too() SELECT 1;
        DROP USER ig_gone;
        CREATE PROCEDURE hidden() SELECT 1; CREATE FUNCTION hidden_number() RETURNS int
            DETERMINISTIC RETURN 1;
        CREATE EVENT later ON SCHEDULE EVERY 1 YEAR DISABLE DO DO 1";
    let Some(mut fixture) = Fixture::new("ig_replace", setup).await else {
        return;
    };
    let mut grants = vec![
        "SELECT, INSERT, CREATE, DROP, REFERENCES, INDEX, ALTER, CREATE VIEW, SHOW VIEW,
            CREATE ROUTINE, ALTER ROUTINE, EXECUTE, EVENT, TRIGGER ON ig_replace.*",
    ];
    if !is_mariadb() {
        grants.push("SYSTEM_USER ON *.*");
    }
    let owner = fixture.open_as("ig_owner", &grants).await;
    let own = "CREATE PROCEDURE own() SELECT 2";
    let made = import(&owner.driver, "ig_replace", own.as_bytes(), true, false).await;
    assert_eq!(made.failed, 0, "{made:?}");
    let names = "SELECT group_concat(name ORDER BY name) FROM (
        SELECT TABLE_NAME AS name FROM information_schema.TABLES WHERE TABLE_SCHEMA = 'ig_replace'
        UNION ALL SELECT ROUTINE_NAME FROM information_schema.ROUTINES
            WHERE ROUTINE_SCHEMA = 'ig_replace'
        UNION ALL SELECT EVENT_NAME FROM information_schema.EVENTS WHERE EVENT_SCHEMA = 'ig_replace'
        UNION ALL SELECT TRIGGER_NAME FROM information_schema.TRIGGERS
            WHERE TRIGGER_SCHEMA = 'ig_replace') AS names";
    let before = fixture.single(names).await;
    assert_eq!(before.split(',').count(), 11, "{before}");
    let mut wanted = request(&[], ExportFormat::Sql);
    wanted.drop_existing = true;

    let script = export(&owner, &wanted).await;
    import_cleanly(&owner.driver, "ig_replace", &script).await;

    assert_eq!(fixture.single(names).await, before);
    assert_eq!(fixture.single("SELECT count(*) FROM orphan").await, "2");
    assert_eq!(fixture.single("SELECT count(*) FROM t").await, "2");
    assert_eq!(
        left_out(&script),
        [
            "view `broken`, it reads something that is missing",
            "function `hidden_number`, this account may not read its definition",
            "procedure `hidden`, this account may not read its definition",
            "procedure `hidden_too`, this account may not read its definition",
        ]
    );
    assert!(script.contains("DROP PROCEDURE IF EXISTS `own`;"));

    let reader = fixture
        .open_as("ig_owner", &["SELECT, TRIGGER, EVENT ON ig_replace.*"])
        .await;
    let script = export(&reader, &wanted).await;
    assert!(
        script.contains("view `plain`, this account may not read its definition"),
        "{script}"
    );
    import_cleanly(&fixture.driver, "ig_replace", &script).await;
    assert_eq!(fixture.single(names).await, before);

    let admin = fixture.driver.clone();
    let script = export(&fixture, &wanted).await;
    import_cleanly(&admin, "ig_replace", &script).await;
    assert_eq!(fixture.single(names).await, before);
    fixture.run("DROP USER ig_owner").await;
    fixture.drop().await;
}

#[tokio::test]
async fn warns_about_what_the_account_cannot_see() {
    let setup = "CREATE TABLE a (id int); CREATE TABLE b (id int);
        CREATE TRIGGER touch BEFORE INSERT ON a FOR EACH ROW SET @a = 1;
        CREATE PROCEDURE hidden() SELECT 1; CREATE EVENT later ON SCHEDULE EVERY 1 YEAR DISABLE DO DO 1";
    let Some(mut fixture) = Fixture::new("ig_unseen", setup).await else {
        return;
    };
    let mut wanted = request(&[], ExportFormat::Sql);
    let events = "events, this account may not see them";
    let routines = "functions and procedures, this account may not see them";
    let both = "triggers of `a`, `b`, this account may not see them";
    let warning = ". This file drops these tables, so importing it deletes such triggers for good";

    let reader = fixture
        .open_as("ig_unseeing", &["SELECT, SHOW VIEW ON ig_unseen.*"])
        .await;
    let script = export(&reader, &wanted).await;
    assert_eq!(left_out(&script), [both, routines, events]);
    wanted.drop_existing = true;
    let script = export(&reader, &wanted).await;
    let expected = format!("{both}{warning}");
    assert_eq!(left_out(&script), [&*expected, routines, events]);
    let script = export(&reader, &request(&["b"], ExportFormat::Sql)).await;
    assert_eq!(
        left_out(&script),
        ["triggers of `b`, this account may not see them"]
    );

    let grants = [
        "TRIGGER ON ig_unseen.a",
        "SELECT, EVENT, EXECUTE ON `ig\\_unsee%`.*",
    ];
    let partly = fixture.open_as("ig_unseeing", &grants).await;
    let script = export(&partly, &wanted).await;
    let left = left_out(&script);
    assert_eq!(
        left[0],
        format!("triggers of `b`, this account may not see them{warning}")
    );
    assert!(script.contains("CREATE TRIGGER"), "{script}");

    fixture
        .run("DROP ROLE IF EXISTS ig_seeing; CREATE ROLE ig_seeing; GRANT ALL ON ig_unseen.* TO ig_seeing")
        .await;
    fixture
        .open_as("ig_unseeing", &["SELECT ON ig_unseen.*", "ig_seeing"])
        .await;
    let default = if is_mariadb() {
        "SET DEFAULT ROLE ig_seeing FOR ig_unseeing"
    } else {
        "SET DEFAULT ROLE ig_seeing TO ig_unseeing"
    };
    fixture.run(default).await;
    let session = open(Login {
        username: "ig_unseeing".to_owned(),
        password: "r".to_owned(),
        ..login(Some("ig_unseen"))
    });
    let by_role = Fixture {
        database: "ig_unseen".to_owned(),
        admin: admin().await.unwrap(),
        driver: session.await.unwrap().driver.sql().unwrap(),
    };
    let script = export(&by_role, &wanted).await;
    let shows_routines = "SELECT count(*) FROM information_schema.SCHEMA_PRIVILEGES
        WHERE PRIVILEGE_TYPE = 'SHOW CREATE ROUTINE' AND TABLE_SCHEMA = 'ig_unseen'";
    let hidden: &[_] = if fixture.single(shows_routines).await != "0" {
        &[]
    } else {
        &["procedure `hidden`, this account may not read its definition"]
    };
    assert_eq!(left_out(&script), hidden);
    fixture.run("DROP USER ig_unseeing").await;
    fixture.run("DROP ROLE ig_seeing").await;
    assert_eq!(
        left_out(&export(&fixture, &wanted).await),
        Vec::<&str>::new()
    );
    fixture.drop().await;
}

#[tokio::test]
async fn writes_rows_in_other_formats() {
    let setup = r#"CREATE TABLE `a/b` (r int PRIMARY KEY, `tên, "x"` text, j json, b varbinary(9),
            flag tinyint(1), f float);
        INSERT INTO `a/b` VALUES (1, 'dòng\n"hai"\t,', '{"k": "\\u0001"}', 0x00ff, 1, 0.1),
            (2, NULL, NULL, NULL, 0, 1e30), (3, '', 'null', '', NULL, -5);
        CREATE TABLE none (id int);
        CREATE VIEW seen AS SELECT r FROM `a/b`"#;
    let Some(fixture) = Fixture::new("ig_export_rows", setup).await else {
        return;
    };
    let mut wanted = request(&["a/b", "none", "seen"], ExportFormat::Csv);

    let files = export_files(&fixture, &wanted).await;
    let csv = "r,\"tên, \"\"x\"\"\",j,b,flag,f\n\
        1,\"dòng\n\"\"hai\"\"\t,\",\"{\"\"k\"\": \"\"\\u0001\"\"}\",0x00FF,1,0.1\n\
        2,,,,0,1000000000000000000000000000000\n3,\"\",null,0x,,-5\n";
    let expected = [("a/b", csv), ("none", "id\n"), ("seen", "r\n1\n2\n3\n")];
    let expected = expected.map(|(name, content)| (name.to_owned(), content.to_owned()));
    assert_eq!(files, expected);

    wanted.format = ExportFormat::Json;
    let files = export_files(&fixture, &wanted).await;
    assert_eq!(files[1].1, "[]\n");
    let rows: serde_json::Value = serde_json::from_str(&files[0].1).unwrap();
    assert_eq!(rows[0]["tên, \"x\""], "dòng\n\"hai\"\t,");
    assert_eq!(rows[0]["j"]["k"], "\u{1}");
    assert_eq!(rows[0]["flag"], 1);
    assert_eq!(rows[1]["b"], serde_json::Value::Null);
    assert_eq!(rows.as_array().unwrap().len(), 3);

    wanted.filters = vec![Filter {
        column: Some("tên, \"x\"".to_owned()),
        op: FilterOp::Contains,
        value: Some("HAI".to_owned()),
    }];
    let error = fixture
        .driver
        .export("ig_export_rows", &wanted, &mut Files::default())
        .await;
    assert_eq!(error.unwrap_err().code, ErrorCode::RequestInvalid);
    wanted.scope.tables.truncate(1);
    wanted.format = ExportFormat::Tsv;
    let tsv = export(&fixture, &wanted).await;
    assert!(tsv.starts_with("r\t\"tên, \"\"x\"\"\"\tj\tb"), "{tsv}");
    assert!(
        tsv.contains("\n1\t\"dòng") && !tsv.contains("\n2\t"),
        "{tsv}"
    );
    wanted.format = ExportFormat::Sql;
    let sql = export(&fixture, &wanted).await;
    assert!(
        sql.contains("\n(1, 'dòng\\n") && !sql.contains("\n(2,"),
        "{sql}"
    );
    assert!(sql.starts_with("-- Only the filtered rows\n"), "{sql}");

    wanted.filters.clear();
    wanted.scope.tables[0].data = false;
    let sql = export(&fixture, &wanted).await;
    assert!(
        sql.contains("CREATE TABLE") && !sql.contains("INSERT"),
        "{sql}"
    );
    wanted.scope.tables[0].data = true;
    wanted.scope.tables[0].structure = false;
    wanted.drop_existing = true;
    let sql = export(&fixture, &wanted).await;
    assert!(
        !sql.contains("CREATE TABLE") && !sql.contains("DROP"),
        "{sql}"
    );
    assert!(sql.contains("INSERT"), "{sql}");

    let mut files = Files::default();
    wanted.scope.tables[0].name = "missing".to_owned();
    let error = fixture.driver.export("ig_export_rows", &wanted, &mut files);
    assert_eq!(error.await.unwrap_err().code, ErrorCode::TableNotFound);
    wanted.scope.schema = "public".to_owned();
    let error = fixture.driver.export("ig_export_rows", &wanted, &mut files);
    assert_eq!(error.await.unwrap_err().code, ErrorCode::TableNotFound);
    assert!(files.0.is_empty());
    fixture.drop().await;
}

#[tokio::test]
async fn keeps_one_snapshot() {
    let setup = "CREATE TABLE first (id int, body text);
        INSERT INTO first WITH RECURSIVE s AS (SELECT 1 AS id UNION ALL SELECT id + 1 FROM s WHERE id < 5000)
            SELECT id, repeat(md5(id), 100) FROM s;
        CREATE TABLE second (id int); INSERT INTO second VALUES (1)";
    let Some(fixture) = Fixture::new("ig_snapshot", setup).await else {
        return;
    };
    struct Changing<'a> {
        client: &'a mut Conn,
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
                self.client.query_drop(change).await.unwrap();
                self.is_changed = true;
            }
            self.text.extend_from_slice(&bytes);
            Ok(())
        }
    }
    let Fixture {
        database,
        mut admin,
        driver,
    } = fixture;
    let mut sink = Changing {
        client: &mut admin,
        is_changed: false,
        text: Vec::new(),
    };
    let wanted = request(&["first", "second"], ExportFormat::Sql);
    driver.export(&database, &wanted, &mut sink).await.unwrap();
    let text = String::from_utf8(sink.text).unwrap();
    assert!(text.contains("\n(5000, '"));
    assert!(text.contains("INSERT INTO `second` (`id`) VALUES\n(1);"));
    assert!(text.matches("INSERT INTO `first`").count() > 10);
    assert_eq!(single(&mut admin, "SELECT count(*) FROM first").await, "0");
    let fixture = Fixture {
        database,
        admin,
        driver,
    };
    fixture.drop().await;
}

#[tokio::test]
async fn reports_failed_statements_of_a_script() {
    let Some(mut fixture) = Fixture::new("ig_import_script", "").await else {
        return;
    };
    let database = "ig_import_script";
    let driver = fixture.driver.clone();
    let script = "\u{feff}CREATE TABLE t (id int PRIMARY KEY);\n\n-- hai\n\
        INSERT INTO t VALUES (1), (1);\nDELIMITER //\nCREATE PROCEDURE p()\nBEGIN\n  DO 1;\nEND//\n\
        SELECT * FROM missing//\nDELIMITER ;\n/*!99999 nothing */;\nINSERT INTO t VALUES (9);\n";

    let report = import(&driver, database, script.as_bytes(), false, false).await;
    let places: Vec<_> = report
        .errors
        .iter()
        .map(|e| (e.statement, e.line))
        .collect();
    assert_eq!((report.statements, report.failed), (6, 2));
    assert_eq!(places, [(2, 4), (4, 10)]);
    assert_eq!(
        report.errors[1].message,
        "Table 'ig_import_script.missing' doesn't exist"
    );
    assert_eq!(fixture.single("SELECT sum(id) FROM t").await, "9");

    fixture.run("DROP TABLE t; DROP PROCEDURE p").await;
    let report = import(&driver, database, script.as_bytes(), true, false).await;
    assert_eq!((report.statements, report.failed), (2, 1));

    let script = "INSERT INTO t VALUES (1);\nINSERT INTO t VALUES (1);\nSELECT 1";
    let report = import(&driver, database, script.as_bytes(), false, true).await;
    assert_eq!((report.statements, report.failed), (2, 1));
    assert!(!report.errors[0].message.contains("saved"));
    assert_eq!(fixture.single("SELECT count(*) FROM t").await, "0");

    let script =
        "INSERT INTO t VALUES (1);\nCREATE TABLE u (id int);\nINSERT INTO t VALUES (2), (2)";
    let report = import(&driver, database, script.as_bytes(), false, true).await;
    assert_eq!((report.statements, report.failed), (3, 1));
    let message = &report.errors[0].message;
    assert!(
        message.contains("\nStatements 1 to 2 are saved"),
        "{message}"
    );
    assert_eq!(fixture.single("SELECT count(*) FROM t").await, "1");

    fixture.run("DELETE FROM t").await;
    let script = "BEGIN;\nINSERT INTO t VALUES (1);\nCOMMIT;\nINSERT INTO t VALUES (2);";
    let report = import(&driver, database, script.as_bytes(), true, true).await;
    assert_eq!((report.statements, report.failed), (4, 0));
    let script = "INSERT INTO t VALUES (3);\nROLLBACK;\nINSERT INTO t VALUES (4);";
    let report = import(&driver, database, script.as_bytes(), false, true).await;
    assert_eq!((report.statements, report.failed), (2, 1));
    assert_eq!(report.errors[0].line, 2);
    let script = "INSERT INTO t VALUES (5);\nBEGIN;\nINSERT INTO t VALUES (6);\n";
    let report = import(&driver, database, script.as_bytes(), true, false).await;
    assert_eq!((report.statements, report.failed), (4, 1));
    assert_eq!(
        report.errors[0].message,
        "the file ends inside a transaction, so its changes were undone"
    );
    let ids = "SELECT group_concat(id ORDER BY id) FROM t";
    assert_eq!(fixture.single(ids).await, "1,2,5");

    let many = "SELECT x;".repeat(150);
    let report = import(&driver, database, many.as_bytes(), false, false).await;
    assert_eq!((report.failed, report.errors.len()), (150, 100));

    let limit: usize = fixture
        .single("SELECT @@max_allowed_packet")
        .await
        .parse()
        .unwrap();
    let huge = format!("SELECT length('{}');\nSELECT 1", "x".repeat(limit));
    let report = import(&driver, database, huge.as_bytes(), false, false).await;
    assert_eq!((report.statements, report.failed), (2, 1));
    assert!(report.errors[0].message.contains("max_allowed_packet"));

    let options = SqlImport {
        schema: "-".to_owned(),
        stop_on_error: true,
        transaction: true,
        replace: false,
    };
    let mut source = Chunks::new(b"DO 1;\nSELECT '\xff\xfe';", 7);
    let error = driver.import_sql(database, &options, &mut source).await;
    let error = error.unwrap_err();
    assert_eq!(error.code, ErrorCode::ImportUnreadable);
    assert!(error.message.unwrap().starts_with("line 2:"));
    let mut dump = Chunks::new(b"PGDMP\x01\x0e\x00\x04\x08\x01", 3);
    let error = driver.import_sql(database, &options, &mut dump).await;
    assert_eq!(error.unwrap_err().code, ErrorCode::ArchiveNeedsPostgres);
    fixture.drop().await;
}

struct CutOff(Chunks);

#[async_trait]
impl ByteSource for CutOff {
    async fn next(&mut self) -> Result<Option<Bytes>, AppError> {
        match self.0.next().await? {
            None => {
                let message = "the gzip data is damaged";
                Err(AppError::with_message(ErrorCode::ImportUnreadable, message))
            }
            chunk => Ok(chunk),
        }
    }
}

#[tokio::test]
async fn tells_how_far_an_unreadable_file_came() {
    let Some(mut fixture) = Fixture::new("ig_import_progress", "").await else {
        return;
    };
    let driver = fixture.driver.clone();

    for (script, transaction, statements, saved, rows) in [
        ("INSERT INTO t VALUES (1); INSERT INTO t ", false, 1, 1, "1"),
        (
            "INSERT INTO t VALUES (1); SELECT nope; DO 1;",
            false,
            3,
            2,
            "1",
        ),
        ("INSERT INTO t VALUES (1); DO 1;", true, 2, 0, "0"),
        ("DO 1; BEGIN; INSERT INTO t VALUES (1);", false, 3, 1, "0"),
        (
            "BEGIN; INSERT INTO t VALUES (1); COMMIT; BEGIN; DO 1;",
            false,
            5,
            3,
            "1",
        ),
        (
            "BEGIN; INSERT INTO t VALUES (1); COMMIT AND CHAIN; DO 1;",
            false,
            4,
            3,
            "1",
        ),
        (
            "DO 1; BEGIN; INSERT INTO t VALUES (1); ROLLBACK; DO 1;",
            false,
            5,
            2,
            "0",
        ),
        (
            "BEGIN; INSERT INTO t VALUES (1); CREATE TABLE u (id int);",
            false,
            3,
            3,
            "1",
        ),
        (
            "INSERT INTO t VALUES (1); CREATE TABLE u (id int); INSERT INTO t VALUES (2);",
            true,
            3,
            2,
            "1",
        ),
        (
            "BEGIN; INSERT INTO t VALUES (1); CREATE TABLE t (id int); DO 1;",
            false,
            4,
            3,
            "1",
        ),
        (
            "INSERT INTO t VALUES (1); SELECT '\u{fffd}';",
            false,
            1,
            1,
            "1",
        ),
    ] {
        fixture
            .run("DROP TABLE IF EXISTS t, u; CREATE TABLE t (id int)")
            .await;
        let options = SqlImport {
            schema: "-".to_owned(),
            stop_on_error: false,
            transaction,
            replace: false,
        };
        let mut content = script.as_bytes().to_vec();
        if let Some(start) = script.find('\u{fffd}') {
            content.splice(start..start + 3, [0xff]);
        }
        let mut source = CutOff(Chunks::new(&content, 7));
        let error = driver.import_sql("ig_import_progress", &options, &mut source);
        let error = error.await.unwrap_err();
        assert_eq!(error.code, ErrorCode::ImportUnreadable, "{script}");
        let expected = ImportProgress { statements, saved };
        assert_eq!(error.progress.as_deref(), Some(&expected), "{script}");
        assert_eq!(
            fixture.single("SELECT count(*) FROM t").await,
            rows,
            "{script}"
        );
    }
    fixture.drop().await;
}

#[tokio::test]
async fn tells_what_an_import_could_not_undo() {
    let setup = "CREATE TABLE kept (id int PRIMARY KEY) ENGINE = MyISAM;
        CREATE TABLE safe (id int PRIMARY KEY)";
    let Some(mut fixture) = Fixture::new("ig_import_kept", setup).await else {
        return;
    };
    let database = "ig_import_kept";
    let driver = fixture.driver.clone();
    let kept = "SELECT count(*) FROM kept";

    let script = b"INSERT INTO kept VALUES (1); INSERT INTO safe VALUES (1), (1);";
    let report = import(&driver, database, script, true, true).await;
    let message = &report.errors[0].message;
    assert!(
        message.starts_with("Duplicate entry") && message.ends_with(NOT_UNDONE),
        "{message}"
    );
    let script = b"BEGIN; INSERT INTO kept VALUES (2);";
    let report = import(&driver, database, script, true, false).await;
    assert_eq!(
        report.errors[0].message,
        format!("the file ends inside a transaction, so its changes were undone\n{NOT_UNDONE}")
    );
    let options = SqlImport {
        schema: "-".to_owned(),
        stop_on_error: true,
        transaction: true,
        replace: false,
    };
    let mut source = CutOff(Chunks::new(b"INSERT INTO kept VALUES (3); DO 1;", 7));
    let error = driver.import_sql(database, &options, &mut source).await;
    let message = error.unwrap_err().message.unwrap();
    assert_eq!(message, format!("the gzip data is damaged\n{NOT_UNDONE}"));
    assert_eq!(fixture.single(kept).await, "3");

    let options = RowImport {
        format: RowFormat::Csv,
        header: false,
        mode: RowImportMode::Insert,
    };
    let mut messages = Vec::new();
    for table in ["kept", "safe"] {
        let mut source = Chunks::new(b"10\n11\n10\n", 4);
        let path = fixture.table(table);
        let error = driver.import_rows(path, &options, &mut source).await;
        messages.push(error.unwrap_err().message.unwrap());
    }
    assert!(messages[0].ends_with(NOT_UNDONE), "{}", messages[0]);
    assert!(messages[1].starts_with("Duplicate") && !messages[1].contains(NOT_UNDONE));
    let content: String = (100..700).map(|id| format!("{id}\n")).collect();
    let mut source = CutOff(Chunks::new(content.as_bytes(), 100));
    let error = driver.import_rows(fixture.table("kept"), &options, &mut source);
    let error = error.await.unwrap_err();
    assert_eq!(error.code, ErrorCode::ImportUnreadable);
    assert!(error.message.unwrap().ends_with(NOT_UNDONE));
    fixture.drop().await;
}

#[tokio::test]
async fn never_replaces_text_it_cannot_convert() {
    let setup =
        "CREATE TABLE cyrillic (id int PRIMARY KEY, `chữ` varchar(20) CHARACTER SET cp1251);
        INSERT INTO cyrillic VALUES (1, 'Привет?'), (2, 0x4198), (3, NULL), (4, '');
        CREATE TABLE copied LIKE cyrillic";
    let Some(mut fixture) = Fixture::new("ig_lossy", setup).await else {
        return;
    };
    for format in [ExportFormat::Csv, ExportFormat::Tsv, ExportFormat::Json] {
        let wanted = request(&["cyrillic"], format);
        let mut files = Files::default();
        let exported = fixture.driver.export("ig_lossy", &wanted, &mut files);
        assert_eq!(
            exported.await.unwrap_err().message.unwrap(),
            "Column 'chữ' of table 'cyrillic' has text that cannot be written as UTF-8"
        );
    }

    let mut wanted = request(&["cyrillic"], ExportFormat::Sql);
    wanted.scope.tables[0].structure = false;
    let script = export(&fixture, &wanted).await;
    assert!(script.contains("(1, 'Привет?')"), "{script}");
    let script = script.replace("INTO `cyrillic`", "INTO `copied`");
    import_cleanly(&fixture.driver, "ig_lossy", &script).await;
    let same = "SELECT count(*) FROM cyrillic a JOIN copied b
        ON b.id = a.id AND HEX(a.`chữ`) <=> HEX(b.`chữ`)";
    assert_eq!(fixture.single(same).await, "4");

    fixture.run("DELETE FROM cyrillic WHERE id = 2").await;
    wanted.format = ExportFormat::Csv;
    let csv = export(&fixture, &wanted).await;
    assert_eq!(csv, "id,chữ\n1,Привет?\n3,\n4,\"\"\n");
    fixture.drop().await;
}

#[tokio::test]
async fn loads_rows_into_a_table() {
    let setup = "CREATE TABLE `món` (id int AUTO_INCREMENT PRIMARY KEY, `tên \"x\"` varchar(20),
            qty int DEFAULT 7, twice int AS (qty * 2) STORED, code varchar(5) UNIQUE);
        CREATE TABLE keyless (id int);
        CREATE TABLE many (id int PRIMARY KEY, n decimal(10,2));
        CREATE TABLE wide (id bigint unsigned, code varchar(9), at datetime, n int,
            PRIMARY KEY (id, code, at))";
    let Some(mut fixture) = Fixture::new("ig_import_rows", setup).await else {
        return;
    };
    let driver = fixture.driver.clone();
    let load = async |table: &str, content: &str, format, header, mode| {
        let path = ig_core::TablePath {
            database: "ig_import_rows",
            schema: "-",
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
    let rows = "SELECT group_concat(concat_ws('|', id, coalesce(`tên \"x\"`, 'NULL'), qty, twice)
        ORDER BY id SEPARATOR ' ') FROM `món`";
    use {RowFormat::*, RowImportMode::*};

    let csv = "\u{feff}\"tên \"\"x\"\"\",id\r\n\"a\nb\",1\r\n,2\r\n\"\",0\r\n";
    assert_eq!(load("món", csv, Csv, true, Insert).await, Ok(3));
    assert_eq!(
        fixture.single(rows).await,
        "0||7|14 1|a\nb|7|14 2|NULL|7|14"
    );

    let csv = "id,\"tên \"\"x\"\"\",qty,twice,code\n0,c,1,99,k\n4,d,2,99,l\n";
    assert_eq!(load("món", csv, Csv, true, Upsert).await, Ok(2));
    let expected = "0|c|1|2 1|a\nb|7|14 2|NULL|7|14 4|d|2|4";
    assert_eq!(fixture.single(rows).await, expected);

    let tsv = "5\te,e\t3\t0\t\n";
    assert_eq!(load("món", tsv, Tsv, false, Insert).await, Ok(1));
    assert_eq!(load("món", "id\n5\n", Csv, true, Upsert).await, Ok(1));
    assert_eq!(load("món", "", Csv, true, Insert).await, Ok(0));
    let before = fixture.single(rows).await;

    let refused = [
        ("id\n6\n1\n", Insert, "Duplicate entry '1' for key"),
        (
            "id,qty\n6,1\n7,x\n",
            Insert,
            "line 3: Invalid value for column 'qty': 'x'",
        ),
        (
            "id,qty\n6,1\n7,99999999999\n",
            Insert,
            "line 3: Out of range value for column 'qty'",
        ),
        (
            "id,code\n6,1\n\n7,toolong\n",
            Insert,
            "line 3: expected 2 cells, found 1",
        ),
        (
            "id,code\n6,1\n7,toolong\n",
            Insert,
            "line 3: Data too long for column 'code'",
        ),
        ("id,nope\n6,1\n", Insert, "Unknown column 'nope'"),
        ("qty\n6\n", Upsert, "the file has no column \"id\""),
        (
            "id,code\n9,z\n,k\n",
            Upsert,
            "same value in another unique key",
        ),
        (
            "id,code\n9,z\n8,k\n",
            Upsert,
            "same value in another unique key",
        ),
    ];
    for (content, mode, expected) in refused {
        let error = load("món", content, Csv, true, mode).await.unwrap_err();
        let message = error.message.unwrap();
        assert!(message.contains(expected), "{message}");
    }
    assert_eq!(fixture.single(rows).await, before);
    let error = load("keyless", "id\n1\n", Csv, true, Upsert).await;
    assert_eq!(error.unwrap_err().code, ErrorCode::RowNoKey);
    let error = load("missing", "id\n1\n", Csv, true, Insert).await;
    assert_eq!(error.unwrap_err().code, ErrorCode::TableNotFound);

    for n in [1, 2] {
        let csv = format!(
            "id,code,at,n\n18446744073709551615,A,2026-01-02 03:04:05,{n}\n\
            18446744073709551614,ê,2026-01-02 03:04:05,{n}\n"
        );
        assert_eq!(load("wide", &csv, Csv, true, Upsert).await, Ok(2));
    }
    let wide = "SELECT group_concat(concat_ws('|', id, code, at, n) ORDER BY id) FROM wide";
    assert_eq!(
        fixture.single(wide).await,
        "18446744073709551614|ê|2026-01-02 03:04:05|2,18446744073709551615|A|2026-01-02 03:04:05|2"
    );

    let many: String = (0..1201).map(|n| format!("{n},{n}.25\n")).collect();
    assert_eq!(load("many", &many, Csv, false, Insert).await, Ok(1201));
    let sum = "SELECT concat(count(*), ' ', sum(n)) FROM many";
    assert_eq!(fixture.single(sum).await, "1201 720900.25");
    let error = load(
        "many",
        &format!("{}7,1\n", many.replace("\n", "\n1")),
        Csv,
        false,
        Insert,
    )
    .await;
    assert!(error.is_err());
    assert_eq!(fixture.single(sum).await, "1201 720900.25");
    fixture.drop().await;
}
