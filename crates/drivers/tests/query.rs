mod support;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use ig_core::{ColumnKind, ErrorCode, ExplainRequest, QueryRequest, SqlDriver, StatementResult};
use support::Server;
use tokio_postgres::Client;

fn request(sql: &str) -> QueryRequest {
    QueryRequest {
        query_id: "q".to_owned(),
        schema: Some("public".to_owned()),
        sql: sql.to_owned(),
        row_limit: 1000,
        stop_on_error: true,
        transaction: false,
    }
}

async fn run(driver: &Arc<dyn SqlDriver>, database: &str, sql: &str) -> Vec<StatementResult> {
    let answer = driver
        .run_query(Some(database), &request(sql))
        .await
        .unwrap();
    for result in &answer.results {
        assert_eq!(result.error, None, "{}", result.sql);
    }
    answer.results
}

fn texts(result: &StatementResult) -> Vec<Vec<Option<&str>>> {
    let rows = result.rows.as_ref().unwrap().iter();
    rows.map(|row| {
        let cells = row
            .iter()
            .map(|cell| cell.as_ref().map(|c| c.text.as_str()));
        cells.collect()
    })
    .collect()
}

fn message(result: &StatementResult) -> &str {
    &result.error.as_ref().unwrap().message
}

async fn count(client: &Client, sql: &str) -> i64 {
    client.query_one(sql, &[]).await.unwrap().get(0)
}

async fn wait_until_idle(server: &Server, database: &str) {
    let started = Instant::now();
    loop {
        let sql = format!(
            "SELECT count(*) FROM pg_stat_activity WHERE datname = '{database}'
            AND application_name = 'adminer-instrument' AND state <> 'idle'"
        );
        if count(&server.admin, &sql).await == 0 {
            return;
        }
        assert!(started.elapsed() < Duration::from_secs(3), "still running");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn returns_what_each_statement_did() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "query results";
    let admin = server.create_database(database).await;
    let driver = server.driver(database).await;
    admin
        .batch_execute(
            "CREATE TYPE mood AS ENUM ('vui', 'buồn');
            CREATE DOMAIN price AS numeric(10, 2);
            CREATE SCHEMA \"bán \"\"hàng\";
            CREATE TABLE \"bán \"\"hàng\".item (id int PRIMARY KEY, note text);
            CREATE TABLE item (id int PRIMARY KEY, note text)",
        )
        .await
        .unwrap();

    let results = run(
        &driver,
        database,
        "-- mở đầu\nSELECT 9007199254740993::bigint AS n, 1.50::price AS p, 'vui'::mood AS m,
            '{1,2}'::int[] AS a, '\\x00ff'::bytea AS b, NULL::date AS d, true AS t, true AS t,
            '{\"a\": 1}'::jsonb AS j, 'tên' AS s, '1 day'::interval AS i -- cuối;\n;",
    )
    .await;
    let columns = results[0].columns.as_ref().unwrap();
    let described: Vec<_> = columns
        .iter()
        .map(|c| (c.name.as_str(), c.type_name.as_str(), c.kind))
        .collect();
    assert_eq!(
        described,
        [
            ("n", "bigint", ColumnKind::Number),
            ("p", "numeric", ColumnKind::Number),
            ("m", "mood", ColumnKind::Enum),
            ("a", "integer[]", ColumnKind::Array),
            ("b", "bytea", ColumnKind::Binary),
            ("d", "date", ColumnKind::Date),
            ("t", "boolean", ColumnKind::Boolean),
            ("t", "boolean", ColumnKind::Boolean),
            ("j", "jsonb", ColumnKind::Json),
            ("s", "text", ColumnKind::Text),
            ("i", "interval", ColumnKind::Other),
        ]
    );
    assert_eq!(
        texts(&results[0]),
        [[
            Some("9007199254740993"),
            Some("1.50"),
            Some("vui"),
            Some("{1,2}"),
            Some("\\x00ff"),
            None,
            Some("t"),
            Some("t"),
            Some("{\"a\": 1}"),
            Some("tên"),
            Some("1 day"),
        ]]
    );
    assert!(results[0].sql.starts_with("SELECT 9007199254740993"));
    assert_eq!((results[0].affected, results[0].truncated), (None, false));

    let results = run(
        &driver,
        database,
        "CREATE TEMP TABLE kept (id int);
        INSERT INTO item VALUES (1, 'a'), (2, 'b');
        UPDATE item SET note = 'c' WHERE id > 5;
        WITH gone AS (DELETE FROM item WHERE id = 1 RETURNING *) SELECT * FROM gone;
        INSERT INTO item VALUES (3, 'd') RETURNING id;
        COPY item FROM stdin;\n10\tmười\n11\t\\N\n\\.\nSELECT note FROM item ORDER BY id;
        SELECT * INTO copied FROM item;
        DO $$ BEGIN RAISE NOTICE 'xin chào'; RAISE WARNING 'coi chừng'; END $$;
        SELECT FROM item;
        TABLE kept; VALUES (1), (2); SHOW lock_timeout; SHOW search_path",
    )
    .await;
    let affected: Vec<_> = results.iter().map(|result| result.affected).collect();
    assert_eq!(
        affected[..7],
        [None, Some(2), Some(0), Some(1), Some(1), Some(2), None]
    );
    assert_eq!(texts(&results[3]), [[Some("1"), Some("a")]]);
    assert_eq!(texts(&results[4]), [[Some("3")]]);
    assert_eq!(
        texts(&results[6]),
        [[Some("b")], [Some("d")], [Some("mười")], [None]]
    );
    assert_eq!((results[7].affected, &results[7].rows), (Some(4), &None));
    assert_eq!(
        results[8].notices,
        ["NOTICE: xin chào", "WARNING: coi chừng"]
    );
    assert_eq!(results[9].rows.as_ref().unwrap().len(), 4);
    assert_eq!(texts(&results[10]), [[None; 0]; 0]);
    assert_eq!(texts(&results[11]), [[Some("1")], [Some("2")]]);
    assert_eq!(texts(&results[12]), [[Some("0")]]);
    assert_eq!(texts(&results[13]), [[Some("public")]]);

    let mut elsewhere = request("INSERT INTO item VALUES (7, 'x')");
    elsewhere.schema = Some("bán \"hàng".to_owned());
    driver.run_query(Some(database), &elsewhere).await.unwrap();
    let inside = "SELECT count(*) FROM \"bán \"\"hàng\".item WHERE id = 7";
    assert_eq!(count(&admin, inside).await, 1);

    assert!(
        run(&driver, database, " -- không có gì\n;")
            .await
            .is_empty()
    );
    server.drop_database(database).await;
}

#[tokio::test]
async fn keeps_only_the_first_rows() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "query limits";
    let _admin = server.create_database(database).await;
    let driver = server.driver(database).await;
    let limited = async |sql: &str, row_limit| {
        let mut request = request(sql);
        request.row_limit = row_limit;
        let answer = driver.run_query(Some(database), &request).await.unwrap();
        answer.results.into_iter().next().unwrap()
    };

    let started = Instant::now();
    let endless = "SELECT generate_series(3::bigint, 9e15::bigint) -- hết";
    let result = limited(&format!("WITH s AS ({endless}\n) TABLE s"), 2).await;
    assert_eq!(texts(&result), [[Some("3")], [Some("4")]]);
    assert!(result.truncated);
    let sorted = "SELECT n FROM generate_series(1, 5) n ORDER BY n DESC";
    let result = limited(sorted, 2).await;
    assert_eq!(texts(&result), [[Some("5")], [Some("4")]]);
    assert!(started.elapsed() < Duration::from_secs(5));

    let result = limited(sorted, 5).await;
    assert_eq!((result.rows.unwrap().len(), result.truncated), (5, false));

    let result = limited("EXPLAIN SELECT 1 UNION SELECT 2", 1).await;
    assert_eq!((result.rows.unwrap().len(), result.truncated), (1, true));

    let result = limited("SELECT repeat('ê', 200000)", 1).await;
    let cell = result.rows.unwrap()[0][0].clone().unwrap();
    assert_eq!((cell.text.chars().count(), cell.truncated), (100_000, true));
    server.drop_database(database).await;
}

#[tokio::test]
async fn reports_errors() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "query errors";
    let admin = server.create_database(database).await;
    let driver = server.driver(database).await;
    admin
        .batch_execute(
            "CREATE TABLE parent (id int PRIMARY KEY);
            CREATE TABLE child (id int PRIMARY KEY,
                parent int REFERENCES parent DEFERRABLE INITIALLY DEFERRED)",
        )
        .await
        .unwrap();
    let run = async |sql: &str, stop_on_error, transaction| {
        let mut request = request(sql);
        request.stop_on_error = stop_on_error;
        request.transaction = transaction;
        driver
            .run_query(Some(database), &request)
            .await
            .unwrap()
            .results
    };

    let results = run(
        "SELECT 1;\n  SELECT 'ê' FROM parentt; SELECT 2",
        true,
        false,
    )
    .await;
    assert_eq!(results.len(), 2);
    let error = results[1].error.as_ref().unwrap();
    assert_eq!(error.message, "relation \"parentt\" does not exist");
    assert_eq!(error.position, Some(17));
    assert_eq!((&results[1].columns, &results[1].rows), (&None, &None));

    let results = run("SELECT idd FROM parent", true, false).await;
    let hint = results[0].error.as_ref().unwrap().hint.as_ref().unwrap();
    assert!(hint.contains("parent.id"), "{hint}");

    let script = "INSERT INTO parent VALUES (1); INSERT INTO parent VALUES (1);
        \\d parent\nSELECT 1 / (id - 1) FROM parent; COPY nowhere FROM stdin;\n1\n\\.\n
        COPY parent FROM stdin;\n2\nx\n\\.\n INSERT INTO parent VALUES (3)";
    let results = run(script, false, false).await;
    assert_eq!(results.len(), 7);
    assert!(message(&results[1]).ends_with("\nKey (id)=(1) already exists."));
    assert_eq!(
        message(&results[2]),
        "commands of psql are not supported: \\d parent"
    );
    assert_eq!(message(&results[3]), "division by zero");
    assert_eq!(message(&results[4]), "relation \"nowhere\" does not exist");
    assert!(
        message(&results[5]).contains("COPY parent, line 2, column id: \"x\""),
        "{}",
        message(&results[5])
    );
    assert_eq!(results[6].affected, Some(1));
    assert_eq!(count(&admin, "SELECT count(*) FROM parent").await, 2);

    let refused = "COPY parent (id) FROM stdin WITH (format nothing);\n1\n\\.\nSELECT 1";
    let results = run(refused, false, false).await;
    assert_eq!(results.len(), 1);
    assert_eq!(
        message(&results[0]),
        "COPY format \"nothing\" not recognized\nThe statements after this one were not run."
    );
    let results = run("COPY parent TO STDOUT; SELECT 1", false, false).await;
    assert!(results[0].error.is_some() && results[1].error.is_none());

    let script = "INSERT INTO parent VALUES (4); INSERT INTO parent VALUES (4); SELECT 1";
    let results = run(script, false, true).await;
    assert_eq!(results.len(), 2);
    assert_eq!(count(&admin, "SELECT count(*) FROM parent").await, 2);

    let results = run("INSERT INTO child VALUES (1, 99)", true, true).await;
    assert_eq!((results.len(), results[1].sql.as_str()), (2, "COMMIT"));
    assert!(message(&results[1]).contains("violates foreign key constraint"));
    assert_eq!(count(&admin, "SELECT count(*) FROM child").await, 0);

    run("INSERT INTO child VALUES (1, 1)", true, true).await;
    assert_eq!(count(&admin, "SELECT count(*) FROM child").await, 1);

    let kill = request("SELECT pg_terminate_backend(pg_backend_pid())");
    let lost = driver.run_query(Some(database), &kill).await.unwrap_err();
    assert_eq!(lost.code, ErrorCode::ConnectionLost);
    server.drop_database(database).await;
}

#[tokio::test]
async fn runs_functions_that_write_on_every_row() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "query_volatile";
    let admin = server.create_database(database).await;
    let driver = server.driver(database).await;
    admin
        .batch_execute(
            "CREATE TABLE log (id int);
            CREATE TABLE plain AS SELECT generate_series(1, 5000) AS id;
            CREATE FUNCTION log_it(id int) RETURNS int LANGUAGE sql
                AS 'INSERT INTO log VALUES (id) RETURNING id';
            CREATE FUNCTION \"Log \"\"It\"(id int) RETURNS int LANGUAGE sql AS 'SELECT log_it(id)';
            CREATE FUNCTION doubled(id int) RETURNS int LANGUAGE sql IMMUTABLE AS 'SELECT id * 2';
            CREATE FUNCTION remembered(plain) RETURNS int LANGUAGE sql AS 'SELECT log_it($1.id)';
            CREATE OPERATOR +> (FUNCTION = log_it, RIGHTARG = int);
            CREATE VIEW inner_view AS SELECT log_it(id) AS id FROM plain;
            CREATE VIEW \"Outer View\" AS SELECT * FROM inner_view;
            CREATE VIEW by_operator AS SELECT +> id AS id FROM plain;
            CREATE SCHEMA other;
            CREATE FUNCTION other.hidden(id int) RETURNS int LANGUAGE sql AS 'SELECT log_it(id)'",
        )
        .await
        .unwrap();

    for sql in [
        "SELECT log_it(id) FROM plain",
        "SELECT LOG_IT /* tên */ (id) FROM plain",
        "SELECT \"Log \"\"It\"(id) FROM plain",
        "SELECT U&\"log\\005fit\"(id) FROM plain",
        "SELECT p.remembered FROM plain p",
        "SELECT +> id FROM plain",
        "WITH w AS (SELECT log_it(id) AS id FROM plain) SELECT id FROM w",
        "SELECT * FROM inner_view",
        "TABLE \"Outer View\"",
        "SELECT * FROM by_operator",
        "SELECT other.hidden(id) FROM plain",
    ] {
        let results = run(&driver, database, sql).await;
        assert_eq!(results[0].rows.as_ref().unwrap().len(), 1000, "{sql}");
        assert!(results[0].truncated, "{sql}");
        assert_eq!(
            count(&admin, "SELECT count(*) FROM log").await,
            5000,
            "{sql}"
        );
        admin.batch_execute("TRUNCATE log").await.unwrap();
    }

    admin
        .batch_execute("CREATE VIEW locking AS SELECT id FROM plain FOR SHARE")
        .await
        .unwrap();
    for sql in [
        "SELECT id FROM plain FOR UPDATE",
        "SELECT id FROM plain FOR NO KEY UPDATE",
        "SELECT id FROM plain FOR SHARE",
        "SELECT id FROM plain p for /* giữ */ key\nshare OF p SKIP LOCKED",
        "WITH w AS MATERIALIZED (SELECT id FROM plain FOR SHARE) SELECT id FROM w",
        "SELECT * FROM locking",
    ] {
        admin
            .batch_execute("DELETE FROM plain; INSERT INTO plain SELECT generate_series(1, 5000)")
            .await
            .unwrap();
        let results = run(&driver, database, sql).await;
        assert!(results[0].truncated, "{sql}");
        assert_eq!(results[0].affected, None, "{sql}");
        let locked = "SELECT count(*) FROM plain WHERE xmax <> 0";
        assert_eq!(count(&admin, locked).await, 5000, "{sql}");
    }

    let started = Instant::now();
    let endless = "SELECT doubled(1), n FROM (SELECT generate_series(1, 9e15::bigint) AS n) s";
    let results = run(&driver, database, endless).await;
    assert!(results[0].truncated);
    assert!(started.elapsed() < Duration::from_secs(5));
    server.drop_database(database).await;
}

#[tokio::test]
async fn keeps_one_transaction_whatever_the_script_says() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "query_one_transaction";
    let admin = server.create_database(database).await;
    let driver = server.driver(database).await;
    admin
        .batch_execute("CREATE TABLE t (id int PRIMARY KEY)")
        .await
        .unwrap();
    let run = async |sql: &str| {
        let mut request = request(sql);
        request.transaction = true;
        let answer = driver.run_query(Some(database), &request).await.unwrap();
        assert!(!answer.open_transaction, "{sql}");
        answer.results
    };

    for control in [
        "BEGIN",
        "begin work",
        "START TRANSACTION ISOLATION LEVEL SERIALIZABLE",
        "COMMIT",
        "COMMIT AND CHAIN",
        "END",
        "END TRANSACTION AND CHAIN",
    ] {
        let script = format!("INSERT INTO t VALUES (1); {control}; SELECT 1 / 0");
        let results = run(&script).await;
        assert_eq!(results.len(), 3, "{control}");
        assert_eq!(results[1].error, None, "{control}");
        assert!(results[1].notices[0].contains("skipped"), "{control}");
        assert_eq!(message(&results[2]), "division by zero", "{control}");
        assert_eq!(
            count(&admin, "SELECT count(*) FROM t").await,
            0,
            "{control}"
        );
    }

    for control in [
        "ROLLBACK",
        "ROLLBACK WORK AND CHAIN",
        "abort",
        "PREPARE TRANSACTION 'x'",
        "COMMIT PREPARED 'x'",
    ] {
        let script = format!("INSERT INTO t VALUES (1); {control}; INSERT INTO t VALUES (2)");
        let results = run(&script).await;
        assert_eq!(results.len(), 2, "{control}");
        assert!(results[1].error.is_some(), "{control}");
        assert_eq!(
            count(&admin, "SELECT count(*) FROM t").await,
            0,
            "{control}"
        );
    }

    let results = run(
        "BEGIN; INSERT INTO t VALUES (1); SAVEPOINT a; INSERT INTO t VALUES (2);
        ROLLBACK TO a; SAVEPOINT b; INSERT INTO t VALUES (3); RELEASE b;
        ROLLBACK WORK TO SAVEPOINT a; INSERT INTO t VALUES (4); COMMIT",
    )
    .await;
    assert!(results.iter().all(|result| result.error.is_none()));
    assert_eq!(count(&admin, "SELECT sum(id) FROM t").await, 5);
    server.drop_database(database).await;
}

#[tokio::test]
async fn tells_about_a_transaction_left_open() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "query_open";
    let admin = server.create_database(database).await;
    let driver = server.driver(database).await;
    admin
        .batch_execute("CREATE TABLE t (id int PRIMARY KEY, n int); INSERT INTO t VALUES (1, 0)")
        .await
        .unwrap();

    for (sql, stop_on_error, transaction, open, stored) in [
        ("BEGIN; UPDATE t SET n = 9", true, false, true, 0),
        (
            "START TRANSACTION; UPDATE t SET n = 9; SELECT 1",
            true,
            false,
            true,
            0,
        ),
        (
            "BEGIN; UPDATE t SET n = 9; UPDATE missing SET n = 1",
            true,
            false,
            true,
            0,
        ),
        (
            "BEGIN; UPDATE t SET n = 9; SELECT 1 / 0",
            false,
            false,
            true,
            0,
        ),
        (
            "BEGIN; UPDATE t SET n = 9; COMMIT AND CHAIN",
            true,
            false,
            true,
            9,
        ),
        (
            "BEGIN; UPDATE t SET n = 8; COPY t FROM stdin (format nothing);\n\\.\n",
            true,
            false,
            true,
            9,
        ),
        (
            "COPY t FROM stdin (format nothing);\n\\.\n",
            true,
            false,
            false,
            9,
        ),
        ("BEGIN; UPDATE t SET n = 1; COMMIT", true, false, false, 1),
        ("BEGIN; UPDATE t SET n = 9; ROLLBACK", true, false, false, 1),
        ("UPDATE t SET n = 2 -- BEGIN", true, false, false, 2),
        ("SELECT 'BEGIN'", true, false, false, 2),
        (
            "DO $$ BEGIN UPDATE t SET n = 3; END $$",
            true,
            false,
            false,
            3,
        ),
        ("SELECT 1 / 0", true, false, false, 3),
        ("", true, false, false, 3),
        ("UPDATE t SET n = 4", true, true, false, 4),
        ("UPDATE t SET n = 9; SELECT 1 / 0", true, true, false, 4),
    ] {
        let mut request = request(sql);
        request.stop_on_error = stop_on_error;
        request.transaction = transaction;
        let answer = driver.run_query(Some(database), &request).await.unwrap();
        assert_eq!(answer.open_transaction, open, "{sql}");
        assert_eq!(
            count(&admin, "SELECT n::bigint FROM t").await,
            stored,
            "{sql}"
        );
    }
    server.drop_database(database).await;
}

#[tokio::test]
async fn stops_in_the_database() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "query_cancel";
    let admin = server.create_database(database).await;
    let driver = server.driver(database).await;
    admin
        .batch_execute("CREATE TABLE t (id int)")
        .await
        .unwrap();
    let slow = "INSERT INTO t VALUES (1); SELECT pg_sleep(60); INSERT INTO t VALUES (2)";
    let is_sleeping = "SELECT count(*) FROM pg_stat_activity
        WHERE datname = 'query_cancel' AND state = 'active' AND wait_event = 'PgSleep'";
    let start = || {
        let running = driver.clone();
        tokio::spawn(async move { running.run_query(Some(database), &request(slow)).await })
    };
    let wait_until_asleep = async || {
        while count(&server.admin, is_sleeping).await == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };

    driver.cancel_query("nothing");
    let task = start();
    wait_until_asleep().await;
    let started = Instant::now();
    driver.cancel_query("q");
    let error = task.await.unwrap().unwrap_err();
    assert_eq!(error.code, ErrorCode::QueryCancelled);
    wait_until_idle(&server, database).await;
    assert!(started.elapsed() < Duration::from_secs(2));

    let task = start();
    wait_until_asleep().await;
    task.abort();
    wait_until_idle(&server, database).await;
    assert_eq!(count(&admin, "SELECT sum(id) FROM t").await, 2);
    server.drop_database(database).await;
}

#[tokio::test]
async fn leaves_the_other_screens_working() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "query_pool";
    let _admin = server.create_database(database).await;
    let driver = server.driver(database).await;
    let running: Vec<_> = (0..8)
        .map(|number| {
            let driver = driver.clone();
            tokio::spawn(async move {
                let mut request = request("SELECT pg_sleep(2)");
                request.query_id = number.to_string();
                driver.run_query(Some(database), &request).await
            })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let started = Instant::now();
    driver.tables(database, "public").await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(1));
    for task in running {
        task.await.unwrap().unwrap();
    }
    server.drop_database(database).await;
}

#[tokio::test]
async fn explains_without_changing_anything() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "query_explain";
    let admin = server.create_database(database).await;
    let driver = server.driver(database).await;
    admin
        .batch_execute("CREATE TABLE t (id int)")
        .await
        .unwrap();
    let explain = async |sql: &str, analyze| {
        let request = ExplainRequest {
            schema: Some("public".to_owned()),
            sql: sql.to_owned(),
            analyze,
        };
        driver.explain(Some(database), &request).await
    };

    let plan = explain("SELECT * FROM t;", false).await.unwrap().plan;
    assert!(plan.starts_with("Seq Scan on t"), "{plan}");
    let insert = "INSERT INTO t SELECT generate_series(1, 7)";
    let plan = explain(insert, true).await.unwrap().plan;
    assert!(
        plan.contains("actual time") && plan.contains('\n'),
        "{plan}"
    );
    assert_eq!(count(&admin, "SELECT count(*) FROM t").await, 0);

    for (sql, code) in [
        ("SELECT * FROM missing", ErrorCode::QueryFailed),
        ("SELECT 1; DROP TABLE t", ErrorCode::RequestInvalid),
        ("\\d t", ErrorCode::RequestInvalid),
        ("", ErrorCode::RequestInvalid),
    ] {
        assert_eq!(explain(sql, true).await.unwrap_err().code, code, "{sql}");
    }
    assert_eq!(count(&admin, "SELECT count(*) FROM t").await, 0);
    server.drop_database(database).await;
}
