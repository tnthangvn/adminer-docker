use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use ig_core::{
    ColumnKind, ErrorCode, ExplainRequest, QueryRequest, QueryResults, SqlDriver, StatementResult,
};

use crate::support::{Fixture, NOT_UNDONE, is_mariadb, sessions};

fn request(sql: &str) -> QueryRequest {
    QueryRequest {
        query_id: "q".to_owned(),
        schema: Some("-".to_owned()),
        sql: sql.to_owned(),
        row_limit: 1000,
        stop_on_error: true,
        transaction: false,
    }
}

async fn run(fixture: &Fixture, sql: &str) -> Vec<StatementResult> {
    let request = request(sql);
    let answer = fixture.driver.run_query(Some(&fixture.database), &request);
    let answer = answer.await.unwrap();
    for result in &answer.results {
        assert_eq!(result.error, None, "{}", result.sql);
    }
    answer.results
}

fn texts(result: &StatementResult) -> Vec<Vec<Option<&str>>> {
    let rows = result.rows.as_ref().unwrap().iter();
    rows.map(|row| {
        let cells = row.iter();
        cells
            .map(|cell| cell.as_ref().map(|c| c.text.as_str()))
            .collect()
    })
    .collect()
}

fn message(result: &StatementResult) -> &str {
    &result.error.as_ref().unwrap().message
}

#[tokio::test]
async fn returns_what_each_statement_did() {
    let setup = "CREATE TABLE kinds (n bigint unsigned, p decimal(10,2), f float, d double, t tinyint(1),
            b bit(4), e enum('vui','buồn'), s set('a','b'), j json, raw varbinary(9), bl blob,
            tx text, da date, dt datetime(3), ts timestamp NULL, ti time, y year, g point);
        INSERT INTO kinds VALUES (18446744073709551615, 1.50, 0.1, 0.1, 1, 5, 'vui', 'a,b', '{\"a\": 1}',
            0x00FF, 'ab', 'tên', '2026-01-02', '2026-01-02 03:04:05.678', NULL, '-12:00:00', 2026, NULL);
        CREATE TABLE item (id int PRIMARY KEY, note text);
        CREATE PROCEDURE both_sets() BEGIN SELECT 1 AS a; SELECT 2 AS b, 3 AS c; END";
    let Some(fixture) = Fixture::new("query results", setup).await else {
        return;
    };

    let results = run(&fixture, "-- mở đầu\nSELECT * FROM kinds -- cuối;\n;").await;
    assert_eq!(results.len(), 1);
    let columns = results[0].columns.as_ref().unwrap();
    let described: Vec<_> = columns
        .iter()
        .map(|c| (c.name.as_str(), c.type_name.as_str(), c.kind))
        .collect();
    let json = if is_mariadb() {
        ("j", "text", ColumnKind::Text)
    } else {
        ("j", "json", ColumnKind::Json)
    };
    assert_eq!(
        described,
        [
            ("n", "bigint unsigned", ColumnKind::Number),
            ("p", "decimal", ColumnKind::Number),
            ("f", "float", ColumnKind::Number),
            ("d", "double", ColumnKind::Number),
            ("t", "tinyint", ColumnKind::Number),
            ("b", "bit", ColumnKind::Other),
            ("e", "enum", ColumnKind::Enum),
            ("s", "set", ColumnKind::Other),
            json,
            ("raw", "varbinary", ColumnKind::Binary),
            ("bl", "blob", ColumnKind::Binary),
            ("tx", "text", ColumnKind::Text),
            ("da", "date", ColumnKind::Date),
            ("dt", "datetime", ColumnKind::Timestamp),
            ("ts", "timestamp", ColumnKind::Timestamp),
            ("ti", "time", ColumnKind::Time),
            ("y", "year", ColumnKind::Number),
            ("g", "geometry", ColumnKind::Other),
        ]
    );
    assert_eq!(
        texts(&results[0])[0]
            .iter()
            .map(|c| c.unwrap_or("NULL"))
            .collect::<Vec<_>>(),
        [
            "18446744073709551615",
            "1.50",
            "0.1",
            "0.1",
            "1",
            "0101",
            "vui",
            "a,b",
            "{\"a\": 1}",
            "0x00FF",
            "0x6162",
            "tên",
            "2026-01-02",
            "2026-01-02 03:04:05.678",
            "NULL",
            "-12:00:00",
            "2026",
            "NULL",
        ]
    );
    assert!(results[0].sql.starts_with("SELECT * FROM kinds"));

    let results = run(
        &fixture,
        "INSERT INTO item VALUES (1, 'a'), (2, 'b');
        UPDATE item SET note = 'c' WHERE id > 5;
        /*!40000 DELETE FROM item WHERE id = 1 */;
        CREATE TEMPORARY TABLE kept (id int);
        INSERT IGNORE INTO item VALUES (2, 'x');
        CALL both_sets();
        DELIMITER ;;
        CREATE PROCEDURE p() BEGIN SELECT ';'; END;;
        delimiter ;
        SHOW TABLES LIKE '%i%'; SELECT id FROM kept; SET @x = 5; SELECT @x AS x, @x AS x, NULL",
    )
    .await;
    let affected: Vec<_> = results.iter().map(|result| result.affected).collect();
    assert_eq!(affected[..5], [Some(2), Some(0), Some(1), None, Some(0)]);
    assert_eq!(results[4].notices.len(), 1);
    assert!(results[4].notices[0].starts_with("WARNING: Duplicate entry '2'"));
    assert_eq!(texts(&results[5]), [[Some("1")]]);
    assert_eq!(texts(&results[6]), [[Some("2"), Some("3")]]);
    assert_eq!(results[6].sql, "CALL both_sets()");
    assert_eq!((&results[7].rows, results[7].affected), (&None, None));
    assert_eq!(texts(&results[8]), [[Some("item")], [Some("kinds")]]);
    assert_eq!(texts(&results[9]), Vec::<Vec<Option<&str>>>::new());
    assert_eq!(texts(&results[11]), [[Some("5"), Some("5"), None]]);
    assert_eq!(results.len(), 12);

    assert!(run(&fixture, " -- không có gì\n;").await.is_empty());
    for sql in [
        "SHOW VARIABLES",
        "SHOW STATUS",
        "SHOW PROCESSLIST",
        "SHOW CREATE TABLE item",
        "DESCRIBE item",
        "EXPLAIN SELECT * FROM item",
        "SHOW ENGINES",
        "SHOW INDEX FROM item",
    ] {
        for result in run(&fixture, sql).await {
            let columns = result.columns.unwrap();
            let binary = columns.iter().find(|c| c.kind == ColumnKind::Binary);
            assert_eq!(binary, None, "{sql}");
        }
    }

    let mut elsewhere = request("SELECT 1");
    elsewhere.schema = Some("public".to_owned());
    let error = fixture
        .driver
        .run_query(Some(&fixture.database), &elsewhere)
        .await;
    assert_eq!(error.unwrap_err().code, ErrorCode::TableNotFound);
    fixture.drop().await;
}

#[tokio::test]
async fn follows_the_modes_of_the_server_and_the_script() {
    let setup = "CREATE TABLE t (note varchar(20))";
    let Some(mut fixture) = Fixture::new("query_modes", setup).await else {
        return;
    };

    let results = run(
        &fixture,
        r#"SET sql_mode = ''; SELECT 'a\';b', "c";
        SET sql_mode = 'ANSI_QUOTES,NO_BACKSLASH_ESCAPES'; SELECT 'a\', "note" FROM "t";
        INSERT INTO t VALUES ('\'); SET sql_mode = DEFAULT; SELECT note FROM t"#,
    )
    .await;

    assert_eq!(texts(&results[1]), [[Some("a';b"), Some("c")]]);
    assert_eq!(results[3].columns.as_ref().unwrap().len(), 2);
    assert_eq!(texts(&results[6]), [[Some("\\")]]);
    let expected = fixture.single("SELECT @@GLOBAL.sql_mode").await;
    let results = run(&fixture, "SELECT @@sql_mode").await;
    assert_eq!(texts(&results[0]), [[Some(expected.as_str())]]);
    fixture.drop().await;
}

#[tokio::test]
async fn keeps_only_the_first_rows() {
    let setup = "CREATE TABLE n (id int PRIMARY KEY);
        INSERT INTO n WITH RECURSIVE s AS (SELECT 1 AS id UNION ALL SELECT id + 1 FROM s WHERE id < 2000)
            SELECT id FROM s";
    let Some(fixture) = Fixture::new("query limits", setup).await else {
        return;
    };
    let limited = async |sql: &str, row_limit| {
        let mut request = request(sql);
        request.row_limit = row_limit;
        let answer = fixture.driver.run_query(Some(&fixture.database), &request);
        let answer = answer.await.unwrap();
        assert_eq!(answer.results[0].error, None);
        answer.results
    };

    let started = Instant::now();
    let huge = "SELECT a.id FROM n a, n b, n c ORDER BY a.id LIMIT 8000000000";
    let results = limited("SELECT a.id FROM n a, n b, n c, n d; SELECT 'sau'", 2).await;
    assert_eq!(
        (
            results[0].rows.as_ref().unwrap().len(),
            results[0].truncated
        ),
        (2, true)
    );
    assert_eq!(texts(&results[1]), [[Some("sau")]]);
    let endless = huge.replace(" ORDER BY a.id", "");
    let results = limited(&format!("{endless}; SELECT 'sau'"), 2).await;
    assert_eq!(
        (
            results[0].rows.as_ref().unwrap().len(),
            results[0].truncated
        ),
        (2, true)
    );
    assert_eq!(texts(&results[1]), [[Some("sau")]]);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );

    let sorted = "(SELECT id FROM n WHERE id <= 5) UNION (SELECT 9) ORDER BY id DESC";
    let results = limited(sorted, 2).await;
    assert_eq!(texts(&results[0]), [[Some("9")], [Some("5")]]);
    let results = limited(sorted, 6).await;
    assert_eq!(
        (
            results[0].rows.as_ref().unwrap().len(),
            results[0].truncated
        ),
        (6, false)
    );

    let script = "CREATE TABLE copied AS SELECT * FROM n; INSERT INTO copied SELECT * FROM n;
        SELECT count(*) FROM copied";
    let results = limited(script, 1).await;
    assert_eq!(texts(&results[2]), [[Some("4000")]]);

    let results = limited("SELECT repeat('ê', 200000), repeat(0x00, 200000)", 1).await;
    let row = &results[0].rows.as_ref().unwrap()[0];
    let cell = row[0].as_ref().unwrap();
    assert_eq!((cell.text.chars().count(), cell.truncated), (100_000, true));
    let cell = row[1].as_ref().unwrap();
    assert_eq!((cell.text.len(), cell.truncated), (100_000, true));
    fixture.drop().await;
}

#[tokio::test]
async fn runs_functions_for_every_row() {
    let setup = "CREATE TABLE n (id int PRIMARY KEY);
        INSERT INTO n WITH RECURSIVE s AS (SELECT 1 AS id UNION ALL SELECT id + 1 FROM s WHERE id < 2000)
            SELECT id FROM s;
        CREATE TABLE log (id int);
        CREATE FUNCTION `ghi lại`(x int) RETURNS int DETERMINISTIC
            BEGIN INSERT INTO log VALUES (x); RETURN x; END;
        CREATE FUNCTION noted(x int) RETURNS int DETERMINISTIC RETURN `ghi lại`(x);
        CREATE VIEW inner_view AS SELECT noted(id) AS id FROM n;
        CREATE VIEW outer_view AS SELECT id + 1 AS id FROM inner_view";
    let Some(mut fixture) = Fixture::new("query_effects", setup).await else {
        return;
    };

    for sql in [
        "SELECT `ghi lại`(id) FROM n",
        "SELECT NOTED(id) FROM n",
        "WITH a AS (SELECT id FROM n) SELECT query_effects.noted(id) FROM a",
        "SELECT * FROM outer_view",
        "SELECT @x := id, noted(id) FROM n",
    ] {
        fixture.run("DELETE FROM log").await;
        let mut request = request(sql);
        request.row_limit = 10;
        let answer = fixture.driver.run_query(Some("query_effects"), &request);
        let result = answer.await.unwrap().results.remove(0);
        assert_eq!(result.error, None, "{sql}");
        assert_eq!(
            (result.rows.unwrap().len(), result.truncated),
            (10, true),
            "{sql}"
        );
        assert_eq!(
            fixture.single("SELECT count(*) FROM log").await,
            "2000",
            "{sql}"
        );
    }

    let mut limited = request(&format!(
        "SELECT id FROM n; UPDATE n SET id = id + 5000 WHERE id < 4; SELECT row_count();
        SELECT max(id) INTO @last FROM (SELECT id FROM n) x; SELECT @last;
        SELECT id FROM n INTO OUTFILE '/tmp/ig_rows_{}.txt';
        SET sql_select_limit = 3; SELECT id FROM n",
        std::process::id()
    ));
    limited.row_limit = 10;
    let answer = fixture.driver.run_query(Some("query_effects"), &limited);
    let results = answer.await.unwrap().results;
    assert_eq!(texts(&results[2]), [[Some("3")]]);
    assert_eq!(texts(&results[4]), [[Some("5003")]]);
    assert_eq!(results[5].affected, Some(2000), "{:?}", results[5].error);
    assert_eq!((texts(&results[7]).len(), results[7].truncated), (3, false));
    fixture.drop().await;
}

#[tokio::test]
async fn reports_errors() {
    let setup = "CREATE TABLE parent (id int PRIMARY KEY)";
    let Some(mut fixture) = Fixture::new("query errors", setup).await else {
        return;
    };
    let driver = fixture.driver.clone();
    let database = fixture.database.clone();
    let run = async |sql: &str, stop_on_error, transaction| {
        let mut request = request(sql);
        request.stop_on_error = stop_on_error;
        request.transaction = transaction;
        driver
            .run_query(Some(&database), &request)
            .await
            .unwrap()
            .results
    };

    let results = run(
        "SELECT 1;\n  SELECT 'ê',\n FROM parent; SELECT 2",
        true,
        false,
    )
    .await;
    assert_eq!(results.len(), 2);
    let error = results[1].error.as_ref().unwrap();
    assert!(
        error.message.contains("near 'FROM parent' at line 2"),
        "{}",
        error.message
    );
    assert_eq!(error.position, Some(14));
    assert_eq!((&results[1].columns, &results[1].rows), (&None, &None));

    let script = "INSERT INTO parent VALUES (1); INSERT INTO parent VALUES (1);
        SELECT * FROM missing; INSERT INTO parent VALUES (3)";
    let results = run(script, false, false).await;
    assert_eq!(results.len(), 4);
    assert!(message(&results[1]).starts_with("Duplicate entry '1' for key"));
    assert_eq!(
        message(&results[2]),
        "Table 'query errors.missing' doesn't exist"
    );
    assert_eq!(results[2].error.as_ref().unwrap().position, None);
    assert_eq!(fixture.single("SELECT count(*) FROM parent").await, "2");

    let script = "INSERT INTO parent VALUES (4); INSERT INTO parent VALUES (4); SELECT 1";
    let results = run(script, false, true).await;
    assert_eq!(results.len(), 2);
    assert_eq!(results[1].error.as_ref().unwrap().hint, None);
    assert_eq!(fixture.single("SELECT count(*) FROM parent").await, "2");

    let script = "INSERT INTO parent VALUES (4); CREATE TABLE extra (id int);
        INSERT INTO parent VALUES (5); INSERT INTO parent VALUES (5); SELECT 1";
    let results = run(script, false, true).await;
    assert_eq!(results.len(), 4);
    let hint = results[3].error.as_ref().unwrap().hint.as_ref().unwrap();
    assert!(hint.starts_with("Statements 1 to 2 are saved"), "{hint}");
    let ids = "SELECT group_concat(id ORDER BY id) FROM parent";
    assert_eq!(fixture.single(ids).await, "1,3,4");

    let script = "INSERT INTO parent VALUES (5); CREATE TABLE extra (id int); SELECT 1";
    let results = run(script, false, true).await;
    assert_eq!(results.len(), 2);
    let hint = results[1].error.as_ref().unwrap().hint.as_ref().unwrap();
    assert!(hint.starts_with("Statements 1 to 1 are saved"), "{hint}");
    assert_eq!(fixture.single(ids).await, "1,3,4,5");
    let results = run("CREATE TABLE extra (id int); SELECT 1", false, true).await;
    assert_eq!(results[0].error.as_ref().unwrap().hint, None);

    let script = "INSERT INTO parent VALUES (6); DROP TABLE extra; INSERT INTO parent VALUES (7)";
    run(script, true, true).await;
    assert_eq!(fixture.single(ids).await, "1,3,4,5,6,7");

    let script = "BEGIN; INSERT INTO parent VALUES (8); COMMIT; SAVEPOINT a;
        INSERT INTO parent VALUES (9); ROLLBACK TO a; START TRANSACTION; SELECT nope";
    let results = run(script, false, true).await;
    assert_eq!(
        (
            results.len(),
            results.iter().position(|r| r.error.is_some())
        ),
        (8, Some(7))
    );
    assert_eq!(results[7].error.as_ref().unwrap().hint, None);
    assert_eq!(fixture.single(ids).await, "1,3,4,5,6,7");
    run(script.trim_end_matches("; SELECT nope"), false, true).await;
    assert_eq!(fixture.single(ids).await, "1,3,4,5,6,7,8");
    let results = run(
        "INSERT INTO parent VALUES (9); ROLLBACK; SELECT 1",
        false,
        true,
    )
    .await;
    assert_eq!(results.len(), 2);
    assert!(message(&results[1]).starts_with("ROLLBACK stops the script"));
    assert_eq!(fixture.single(ids).await, "1,3,4,5,6,7,8");

    let local = "LOAD DATA LOCAL INFILE '/etc/hostname' INTO TABLE parent; SELECT 1";
    let answer = driver.run_query(Some(&database), &request(local)).await;
    assert!(answer.is_err() || answer.unwrap().results[0].error.is_some());

    let kill = request("KILL CONNECTION_ID(); SELECT 1; SELECT 2");
    let mut kill = kill;
    kill.stop_on_error = false;
    let lost = driver.run_query(Some(&database), &kill).await.unwrap_err();
    assert_eq!(lost.code, ErrorCode::ConnectionLost);
    fixture.drop().await;
}

#[tokio::test]
async fn tells_about_a_transaction_left_open() {
    let setup = "CREATE TABLE t (id int PRIMARY KEY, n int); INSERT INTO t VALUES (1, 0);
        CREATE PROCEDURE in_a_body() BEGIN UPDATE t SET n = 3; END";
    let Some(mut fixture) = Fixture::new("query_open", setup).await else {
        return;
    };

    for (sql, stop_on_error, transaction, open, stored) in [
        ("BEGIN; UPDATE t SET n = 9", true, false, true, "0"),
        (
            "START TRANSACTION; UPDATE t SET n = 9; SELECT 1",
            true,
            false,
            true,
            "0",
        ),
        (
            "BEGIN; UPDATE t SET n = 9; UPDATE missing SET n = 1",
            true,
            false,
            true,
            "0",
        ),
        (
            "BEGIN; UPDATE t SET n = 9; SELECT nope; DO 1",
            false,
            false,
            true,
            "0",
        ),
        (
            "SET autocommit = 0; UPDATE t SET n = 9",
            true,
            false,
            true,
            "0",
        ),
        (
            "BEGIN; UPDATE t SET n = 9; COMMIT AND CHAIN",
            true,
            false,
            true,
            "9",
        ),
        (
            "BEGIN; UPDATE t SET n = 8; CREATE TABLE made (id int)",
            true,
            false,
            false,
            "8",
        ),
        (
            "BEGIN; UPDATE t SET n = 7; DROP TABLE made; UPDATE t SET n = 6",
            true,
            false,
            false,
            "6",
        ),
        ("BEGIN; UPDATE t SET n = 1; COMMIT", true, false, false, "1"),
        (
            "BEGIN; UPDATE t SET n = 9; ROLLBACK",
            true,
            false,
            false,
            "1",
        ),
        ("UPDATE t SET n = 2 -- BEGIN", true, false, false, "2"),
        ("SELECT 'BEGIN'", true, false, false, "2"),
        ("CALL in_a_body()", true, false, false, "3"),
        ("SELECT nope", true, false, false, "3"),
        ("", true, false, false, "3"),
        ("UPDATE t SET n = 4", true, true, false, "4"),
        ("UPDATE t SET n = 9; SELECT nope", true, true, false, "4"),
    ] {
        let mut request = request(sql);
        request.stop_on_error = stop_on_error;
        request.transaction = transaction;
        let answer: QueryResults = fixture
            .driver
            .run_query(Some(&fixture.database), &request)
            .await
            .unwrap();
        assert_eq!(answer.open_transaction, open, "{sql}");
        assert_eq!(fixture.single("SELECT n FROM t").await, stored, "{sql}");
    }
    fixture.drop().await;
}

#[tokio::test]
async fn stops_in_the_database() {
    let Some(mut fixture) = Fixture::new("query_cancel", "CREATE TABLE t (id int)").await else {
        return;
    };
    let slow = "INSERT INTO t VALUES (1); SELECT sleep(60); INSERT INTO t VALUES (2)";
    let sleeping = "SELECT count(*) FROM information_schema.PROCESSLIST
        WHERE DB = 'query_cancel' AND INFO LIKE 'SELECT sleep%'";
    let driver = fixture.driver.clone();
    let start = || {
        let driver: Arc<dyn SqlDriver> = driver.clone();
        tokio::spawn(async move { driver.run_query(Some("query_cancel"), &request(slow)).await })
    };
    driver.cancel_query("nothing");
    let before = sessions(&mut fixture.admin, "query_cancel").await;

    for is_cancelled in [true, false] {
        let task = start();
        while fixture.single(sleeping).await == "0" {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let started = Instant::now();
        if is_cancelled {
            driver.cancel_query("q");
            let error = task.await.unwrap().unwrap_err();
            assert_eq!(error.code, ErrorCode::QueryCancelled);
        } else {
            task.abort();
        }
        while sessions(&mut fixture.admin, "query_cancel").await != before {
            assert!(started.elapsed() < Duration::from_secs(3), "still running");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    assert_eq!(fixture.single("SELECT sum(id) FROM t").await, "2");
    fixture.drop().await;
}

#[tokio::test]
async fn leaves_the_other_screens_working() {
    let Some(fixture) = Fixture::new("query_pool", "").await else {
        return;
    };
    let running: Vec<_> = (0..8)
        .map(|number| {
            let driver = fixture.driver.clone();
            tokio::spawn(async move {
                let mut request = request("SELECT sleep(2)");
                request.query_id = number.to_string();
                driver.run_query(Some("query_pool"), &request).await
            })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let started = Instant::now();
    fixture.driver.tables("query_pool", "-").await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(1));
    for task in running {
        task.await.unwrap().unwrap();
    }
    fixture.drop().await;
}

#[tokio::test]
async fn tells_what_a_transaction_could_not_undo() {
    let setup = "CREATE TABLE safe (id int PRIMARY KEY);
        CREATE TABLE kept (id int PRIMARY KEY) ENGINE = MyISAM;
        CREATE TABLE watched (id int PRIMARY KEY);
        CREATE TRIGGER watch AFTER INSERT ON watched FOR EACH ROW INSERT INTO kept VALUES (NEW.id)";
    let Some(mut fixture) = Fixture::new("query_engines", setup).await else {
        return;
    };
    let saved = "Statements 1 to 2 are saved and were not undone: a statement that changes a \
        structure ends the transaction in this database.";
    for (sql, hint, rows) in [
        ("INSERT INTO safe VALUES (1); SELECT nope", None, "0,0"),
        (
            "INSERT INTO safe VALUES (1); SELECT * FROM kept; SELECT nope",
            None,
            "0,0",
        ),
        (
            "INSERT INTO safe VALUES (1); INSERT INTO kept VALUES (1); SELECT nope",
            Some(NOT_UNDONE.to_owned()),
            "0,1",
        ),
        (
            "INSERT INTO kept VALUES (1), (1)",
            Some(NOT_UNDONE.to_owned()),
            "0,1",
        ),
        (
            "INSERT INTO watched VALUES (1); ROLLBACK",
            Some(NOT_UNDONE.to_owned()),
            "0,1",
        ),
        (
            "INSERT INTO kept VALUES (1); CREATE TABLE extra (id int); INSERT INTO safe VALUES (1);
                SELECT nope",
            Some(saved.to_owned()),
            "0,1",
        ),
        (
            "INSERT INTO kept VALUES (1); DROP TABLE extra; INSERT INTO kept VALUES (2); SELECT nope",
            Some(format!("{saved}\n{NOT_UNDONE}")),
            "0,2",
        ),
    ] {
        fixture.run("DELETE FROM safe; DELETE FROM kept").await;
        let mut request = request(sql);
        request.transaction = true;
        let answer = fixture
            .driver
            .run_query(Some("query_engines"), &request)
            .await;
        let results = answer.unwrap().results;
        let error = results.last().unwrap().error.as_ref().unwrap();
        assert_eq!(error.hint, hint, "{sql}");
        let counts = "SELECT concat((SELECT count(*) FROM safe), ',', (SELECT count(*) FROM kept))";
        assert_eq!(fixture.single(counts).await, rows, "{sql}");
    }
    fixture.drop().await;
}

#[tokio::test]
async fn measures_no_change_it_cannot_undo() {
    let setup = "CREATE TABLE safe (id int PRIMARY KEY); INSERT INTO safe VALUES (1), (2);
        CREATE TABLE `my kept` (id int PRIMARY KEY) ENGINE = MyISAM;
        INSERT INTO `my kept` VALUES (1), (2); CREATE VIEW through AS SELECT id FROM `my kept`;
        CREATE FUNCTION emptied() RETURNS int DETERMINISTIC MODIFIES SQL DATA BEGIN
            DELETE FROM `my kept` WHERE id = 1; RETURN 1; END";
    let Some(mut fixture) = Fixture::new("query_measure", setup).await else {
        return;
    };
    let driver = fixture.driver.clone();
    let explain = async |sql: &str, analyze| {
        let request = ExplainRequest {
            schema: Some("-".to_owned()),
            sql: sql.to_owned(),
            analyze,
        };
        driver.explain(Some("query_measure"), &request).await
    };
    let counts =
        "SELECT concat((SELECT count(*) FROM safe), ',', (SELECT count(*) FROM `my kept`))";

    for sql in [
        "DELETE FROM `my kept`",
        "UPDATE through JOIN safe USING (id) SET through.id = 9 WHERE id = 1",
        "DELETE k FROM `my kept` k JOIN safe USING (id)",
        "WITH s AS (SELECT 1 AS id) DELETE k FROM `my kept` k JOIN s USING (id)",
        "UPDATE safe JOIN `my kept` k USING (id) SET k.id = k.id + 10",
    ] {
        let error = explain(sql, true).await.unwrap_err();
        assert_eq!(
            error.message.as_deref(),
            Some(
                "This was not run: table `query_measure`.`my kept` has no transactions, so what \
                the statement changes could not be undone."
            ),
            "{sql}"
        );
        assert_eq!(fixture.single(counts).await, "2,2", "{sql}");
    }
    assert!(explain("DELETE FROM `my kept`", false).await.is_ok());
    let read = "SELECT * FROM `my kept` JOIN safe USING (id)";
    assert!(explain(read, true).await.is_ok());
    let _ = explain("DELETE FROM safe", true).await;
    let _ = explain("DELETE s FROM safe s JOIN safe USING (id)", true).await;
    assert_eq!(fixture.single(counts).await, "2,2");

    let hidden = explain("SELECT emptied() FROM safe", true).await;
    assert_eq!(fixture.single(counts).await, "2,1");
    assert_eq!(hidden.unwrap_err().message.as_deref(), Some(NOT_UNDONE));
    fixture.drop().await;
}

#[tokio::test]
async fn explains_without_changing_anything() {
    let setup = "CREATE TABLE t (id int); INSERT INTO t VALUES (1), (2)";
    let Some(mut fixture) = Fixture::new("query_explain", setup).await else {
        return;
    };
    let driver = fixture.driver.clone();
    let explain = async |sql: &str, analyze| {
        let request = ExplainRequest {
            schema: Some("-".to_owned()),
            sql: sql.to_owned(),
            analyze,
        };
        driver.explain(Some("query_explain"), &request).await
    };

    let plan = explain("SELECT * FROM t;", false).await.unwrap().plan;
    let (scan, measured) = if is_mariadb() {
        ("\"table_name\": \"t\"", "r_total_time_ms")
    } else {
        ("Table scan on t", "actual time")
    };
    assert!(plan.contains(scan) && !plan.contains(measured), "{plan}");
    let plan = explain("SELECT * FROM t WHERE id > 1", true)
        .await
        .unwrap()
        .plan;
    assert!(plan.contains(measured) && plan.contains('\n'), "{plan}");
    let _ = explain("DELETE FROM t", true).await;
    assert_eq!(fixture.single("SELECT count(*) FROM t").await, "2");

    for (sql, code) in [
        ("SELECT * FROM missing", ErrorCode::QueryFailed),
        ("SELECT 1; DROP TABLE t", ErrorCode::RequestInvalid),
        (
            "DELIMITER ;;\nSELECT 1; DROP TABLE t;;",
            ErrorCode::QueryFailed,
        ),
        ("", ErrorCode::RequestInvalid),
    ] {
        assert_eq!(explain(sql, true).await.unwrap_err().code, code, "{sql}");
    }
    assert_eq!(fixture.single("SELECT count(*) FROM t").await, "2");
    fixture.drop().await;
}
