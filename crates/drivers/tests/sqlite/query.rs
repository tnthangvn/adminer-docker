use std::time::{Duration, Instant};

use ig_core::{
    AppError, ColumnKind, ErrorCode, ExplainRequest, QueryRequest, QueryResults, StatementResult,
};

use super::Fixture;

const ENDLESS: &str = "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c)";

fn request(sql: &str) -> QueryRequest {
    QueryRequest {
        query_id: "one".to_owned(),
        schema: Some("-".to_owned()),
        sql: sql.to_owned(),
        row_limit: 100,
        stop_on_error: true,
        transaction: false,
    }
}

fn explain(sql: &str, analyze: bool) -> ExplainRequest {
    ExplainRequest {
        schema: Some("-".to_owned()),
        sql: sql.to_owned(),
        analyze,
    }
}

async fn run(fixture: &Fixture, request: QueryRequest) -> Result<QueryResults, AppError> {
    fixture.driver.run_query(Some("main"), &request).await
}

async fn results(fixture: &Fixture, sql: &str) -> Vec<StatementResult> {
    run(fixture, request(sql)).await.unwrap().results
}

async fn message(fixture: &Fixture, sql: &str) -> String {
    let error = results(fixture, sql).await.pop().unwrap().error;
    error.unwrap_or_else(|| panic!("{sql}")).message
}

fn cells(result: &StatementResult) -> Vec<Vec<Option<&str>>> {
    let rows = result.rows.as_ref().unwrap().iter();
    rows.map(|row| {
        let cells = row.iter();
        cells
            .map(|cell| cell.as_ref().map(|cell| cell.text.as_str()))
            .collect()
    })
    .collect()
}

#[tokio::test]
async fn runs_statements_one_after_another() {
    let fixture =
        Fixture::new("CREATE TABLE t (id INTEGER PRIMARY KEY, done BOOLEAN, raw BLOB)").await;
    let answer = results(
        &fixture,
        "INSERT INTO t VALUES (1, 1, x'ff'), (2, 0, NULL); -- two; rows
        SELECT done, raw, count(*) OVER (), NULL AS empty, t.* FROM t ORDER BY id;
        UPDATE t SET done = 5 WHERE id > 1 RETURNING done;
        CREATE TRIGGER g AFTER DELETE ON t BEGIN SELECT 1; END;
        WITH d AS (SELECT 1 AS id) DELETE FROM t WHERE id IN (SELECT id FROM d);
        PRAGMA user_version",
    )
    .await;

    assert_eq!(answer.len(), 6);
    assert!(answer.iter().all(|result| result.error.is_none()));
    assert_eq!((answer[0].affected, &answer[0].rows), (Some(2), &None));
    let columns = answer[1].columns.as_ref().unwrap();
    let columns: Vec<_> = columns
        .iter()
        .map(|c| (c.name.as_str(), c.type_name.as_str(), c.kind))
        .collect();
    assert_eq!(
        columns,
        [
            ("done", "BOOLEAN", ColumnKind::Number),
            ("raw", "BLOB", ColumnKind::Binary),
            ("count(*) OVER ()", "INTEGER", ColumnKind::Number),
            ("empty", "", ColumnKind::Other),
            ("id", "INTEGER", ColumnKind::Number),
            ("done", "BOOLEAN", ColumnKind::Number),
            ("raw", "BLOB", ColumnKind::Binary),
        ]
    );
    let one = [
        Some("1"),
        Some("x'ff'"),
        Some("2"),
        None,
        Some("1"),
        Some("1"),
        Some("x'ff'"),
    ];
    let two = [Some("0"), None, Some("2"), None, Some("2"), Some("0"), None];
    assert_eq!(cells(&answer[1]), [one, two]);
    assert_eq!(answer[1].affected, None);
    assert_eq!(
        (answer[2].affected, cells(&answer[2])),
        (Some(1), vec![vec![Some("5")]])
    );
    assert_eq!((answer[3].affected, &answer[3].columns), (None, &None));
    assert_eq!(answer[4].affected, Some(1));
    assert_eq!(cells(&answer[5]), [[Some("0")]]);
}

#[tokio::test]
async fn keeps_only_the_first_rows() {
    let fixture = Fixture::new("CREATE TABLE t (a); INSERT INTO t VALUES (1), (2), (3);").await;
    let limited = |sql: &str| QueryRequest {
        row_limit: 2,
        ..request(sql)
    };
    let endless = format!("{ENDLESS} SELECT n FROM c");
    let started = Instant::now();
    let answer = run(&fixture, limited(&endless)).await.unwrap().results;
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!((cells(&answer[0]).len(), answer[0].truncated), (2, true));

    let answer = run(&fixture, limited("SELECT a FROM t WHERE a < 3")).await;
    assert!(!answer.unwrap().results[0].truncated);
    let answer = run(&fixture, limited("DELETE FROM t RETURNING a"))
        .await
        .unwrap()
        .results;
    assert_eq!((answer[0].affected, answer[0].truncated), (Some(3), true));
    let long = results(&fixture, "SELECT printf('%.200000c', 'x')").await;
    let cell = long[0].rows.as_ref().unwrap()[0][0].clone().unwrap();
    assert_eq!((cell.text.len(), cell.truncated), (100_000, true));
}

#[tokio::test]
async fn reports_errors_with_their_position() {
    let fixture = Fixture::new("CREATE TABLE t (a UNIQUE)").await;
    let mut answer = results(&fixture, "SELECT 'đủ', b FROM t; SELECT 1").await;
    assert_eq!(answer.len(), 1);
    let error = answer.remove(0).error.unwrap();
    assert_eq!(error.message, "no such column: b");
    assert_eq!(error.position, Some(14));

    let go_on = QueryRequest {
        stop_on_error: false,
        ..request("INSERT INTO t VALUES (1), (1); SELECT count(*) FROM t; SELECT 'open")
    };
    let answer = run(&fixture, go_on).await.unwrap().results;
    assert_eq!(answer.len(), 3);
    let error = answer[0].error.as_ref().unwrap();
    assert_eq!(
        (error.message.as_str(), error.position),
        ("UNIQUE constraint failed: t.a", None)
    );
    assert_eq!(cells(&answer[1]), [[Some("0")]]);
    assert!(answer[2].error.is_some());
}

#[tokio::test]
async fn tells_when_a_transaction_was_left_open() {
    let fixture = Fixture::new("CREATE TABLE t (n); INSERT INTO t VALUES (0);").await;
    for (sql, stop_on_error, transaction, open, stored) in [
        ("BEGIN; UPDATE t SET n = 9", true, false, true, "0"),
        ("SAVEPOINT s; UPDATE t SET n = 9", true, false, true, "0"),
        (
            "BEGIN; UPDATE t SET n = 9; SELECT x",
            true,
            false,
            true,
            "0",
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
        ("SELECT x", true, false, false, "2"),
        ("", true, false, false, "2"),
        ("UPDATE t SET n = 3", true, true, false, "3"),
        (
            "BEGIN; UPDATE t SET n = 4; END; SELECT 1",
            true,
            true,
            false,
            "4",
        ),
        ("UPDATE t SET n = 9; SELECT x", false, true, false, "4"),
        (
            "BEGIN; UPDATE t SET n = 9; COMMIT; SELECT x",
            true,
            true,
            false,
            "4",
        ),
        (
            "ROLLBACK; UPDATE t SET n = 9; SELECT x",
            true,
            true,
            false,
            "4",
        ),
    ] {
        let request = QueryRequest {
            stop_on_error,
            transaction,
            ..request(sql)
        };
        let answer = run(&fixture, request).await.unwrap();
        assert_eq!(answer.open_transaction, open, "{sql}");
        assert_eq!(fixture.texts("SELECT quote(n) FROM t"), [stored], "{sql}");
    }
}

#[tokio::test]
async fn a_rollback_ends_a_script_in_one_transaction() {
    for (sql, count, stored) in [
        (
            "INSERT INTO t VALUES (1); ROLLBACK; INSERT INTO t VALUES (2)",
            2,
            vec![],
        ),
        ("rollback transaction; INSERT INTO t VALUES (2)", 1, vec![]),
        (
            "INSERT INTO t VALUES (1); SAVEPOINT a; INSERT INTO t VALUES (2); ROLLBACK TO a;
            ROLLBACK TRANSACTION TO SAVEPOINT a; INSERT INTO t VALUES (3)",
            6,
            vec!["1", "3"],
        ),
    ] {
        let fixture = Fixture::new("CREATE TABLE t (n)").await;
        let request = QueryRequest {
            stop_on_error: false,
            transaction: true,
            ..request(sql)
        };
        let answer = run(&fixture, request).await.unwrap();
        assert_eq!(answer.results.len(), count, "{sql}");
        let error = answer.results[count - 1].error.as_ref();
        assert_eq!(error.is_some(), stored.is_empty(), "{sql}");
        assert!(error.is_none_or(|error| error.message.contains("changes were undone")));
        assert!(!answer.open_transaction, "{sql}");
        assert_eq!(fixture.texts("SELECT quote(n) FROM t"), stored, "{sql}");
    }
}

#[tokio::test]
async fn reports_a_commit_that_fails() {
    let fixture = Fixture::new(
        "CREATE TABLE p (id INTEGER PRIMARY KEY);
        CREATE TABLE c (id INT REFERENCES p DEFERRABLE INITIALLY DEFERRED);",
    )
    .await;
    let request = QueryRequest {
        transaction: true,
        ..request("INSERT INTO c VALUES (1)")
    };
    let answer = run(&fixture, request).await.unwrap();

    assert_eq!(answer.results.len(), 2);
    assert_eq!(answer.results[1].sql, "COMMIT");
    let error = answer.results[1].error.as_ref().unwrap();
    assert_eq!(error.message, "FOREIGN KEY constraint failed");
    assert!(!answer.open_transaction);
    assert_eq!(fixture.texts("SELECT quote(id) FROM c"), [""; 0]);
}

#[tokio::test]
async fn cannot_reach_other_files() {
    let fixture = Fixture::new("CREATE TABLE t (a); INSERT INTO t VALUES (1);").await;
    let folder = fixture.folder.path().display().to_string();
    for sql in [
        format!("ATTACH '{folder}/new.db' AS n"),
        format!("ATTACH DATABASE \"{folder}/new.db\" AS n"),
        format!("ATTACH '{folder}/' || 'new.db' AS n"),
        "ATTACH ':memory:' AS n".to_owned(),
        format!("EXPLAIN ATTACH '{folder}/new.db' AS n"),
        format!("VACUUM INTO '{folder}/new.db'"),
        format!("VACUUM INTO '{folder}/' || 'new.db'"),
        format!("SELECT load_extension('{folder}/new.so')"),
        "SELECT LOAD_EXTENSION('new', 'start')".to_owned(),
    ] {
        let message = message(&fixture, &sql).await;
        let is_refused = ["turned off", "not authorized to use function"]
            .iter()
            .any(|reason| message.contains(reason));
        assert!(is_refused, "{sql}: {message}");
    }
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);

    let answer = results(&fixture, "VACUUM; SELECT a FROM t").await;
    assert_eq!(cells(&answer[1]), [[Some("1")]]);
}

#[tokio::test]
async fn stops_a_cancelled_query() {
    let fixture = Fixture::new("CREATE TABLE t (a)").await;
    let sql = format!("INSERT INTO t VALUES (1); INSERT INTO t {ENDLESS} SELECT max(n) FROM c");
    let started = Instant::now();
    let query = run(&fixture, request(&sql));
    let cancel = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        fixture.driver.cancel_query("other");
        tokio::time::sleep(Duration::from_millis(100)).await;
        fixture.driver.cancel_query("one");
    };
    let (answer, ()) = tokio::join!(query, cancel);

    assert_eq!(answer.unwrap_err().code, ErrorCode::QueryCancelled);
    assert!(started.elapsed() < Duration::from_secs(2));
    results(&fixture, "INSERT INTO t VALUES (2)").await;
    assert_eq!(fixture.texts("SELECT quote(a) FROM t"), ["1", "2"]);
    fixture.driver.cancel_query("one");
}

#[tokio::test]
async fn a_cancelled_script_does_not_go_on_with_the_next_statement() {
    let fixture = Fixture::new("CREATE TABLE t (a)").await;
    let sql = "INSERT INTO t VALUES (1);".repeat(20_000);
    let query = run(&fixture, request(&sql));
    let cancel = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        fixture.driver.cancel_query("one");
    };
    let (answer, ()) = tokio::join!(query, cancel);
    assert_eq!(answer.unwrap_err().code, ErrorCode::QueryCancelled);

    tokio::time::sleep(Duration::from_millis(200)).await;
    let before = fixture.texts("SELECT quote(count(*)) FROM t");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(fixture.texts("SELECT quote(count(*)) FROM t"), before);
}

#[tokio::test]
async fn explains_one_statement() {
    let fixture = Fixture::new(
        "CREATE TABLE t (id INTEGER PRIMARY KEY, a); INSERT INTO t VALUES (1, 1), (2, 2);",
    )
    .await;
    let plan = async |sql: &str, analyze| {
        let plan = fixture
            .driver
            .explain(Some("main"), &explain(sql, analyze))
            .await;
        plan.map(|plan| plan.plan)
    };
    let sql = "SELECT * FROM t WHERE id IN (SELECT a FROM t);";
    let answer = plan(sql, false).await.unwrap();
    assert!(
        answer.starts_with("SEARCH t USING INTEGER PRIMARY KEY"),
        "{answer}"
    );
    assert!(answer.contains("\n  SCAN t"), "{answer}");

    let answer = plan("DELETE FROM t WHERE a > 0", true).await.unwrap();
    assert!(answer.contains("\n\nRows: 2\nTime: "), "{answer}");
    assert_eq!(fixture.texts("SELECT quote(count(*)) FROM t"), ["2"]);

    let error = plan("SELECT 1; SELECT 2", false).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::RequestInvalid);
    let error = plan("SELECT x", false).await.unwrap_err();
    assert_eq!(error.message.as_deref(), Some("no such column: x"));
    assert!(plan("COMMIT", true).await.is_err());
}

#[tokio::test]
async fn knows_only_its_own_schema() {
    let fixture = Fixture::new("CREATE TABLE t (a)").await;
    let elsewhere = QueryRequest {
        schema: Some("public".to_owned()),
        ..request("SELECT 1")
    };
    assert_eq!(
        run(&fixture, elsewhere).await.unwrap_err().code,
        ErrorCode::TableNotFound
    );
    let answer = fixture
        .driver
        .run_query(Some("other"), &request("SELECT 1"))
        .await;
    assert_eq!(answer.unwrap_err().code, ErrorCode::DatabaseNotFound);
}
