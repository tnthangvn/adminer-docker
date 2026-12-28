use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use ig_core::{
    AppError, ApprovedDatabase, Database, DatabaseDraft, ErrorCode, ExplainRequest, QueryRequest,
    QueryResults, SqlDriver,
};
use ig_drivers::Login;
use mysql_async::{Conn, prelude::Queryable};

use crate::support::{admin, login, open, quote, single};

fn draft(name: &str) -> DatabaseDraft {
    DatabaseDraft {
        name: name.to_owned(),
        ..DatabaseDraft::default()
    }
}

async fn create(driver: &Arc<dyn SqlDriver>, draft: DatabaseDraft) -> Result<Database, AppError> {
    let expected_statement = driver.preview_database(&draft).await?.statement;
    let approved = ApprovedDatabase {
        draft,
        expected_statement,
    };
    driver.create_database(&approved).await
}

async fn forget(admin: &mut Conn, names: &[&str]) {
    for name in names {
        let drop = format!("DROP DATABASE IF EXISTS {}", quote(name));
        admin.query_drop(drop).await.unwrap();
    }
}

async fn driver() -> Arc<dyn SqlDriver> {
    open(login(None)).await.unwrap().driver.sql().unwrap()
}

async fn collation_of(admin: &mut Conn, name: &str) -> String {
    let query = format!(
        "SELECT DEFAULT_COLLATION_NAME FROM information_schema.SCHEMATA WHERE SCHEMA_NAME = '{name}'"
    );
    single(admin, &query).await
}

#[tokio::test]
async fn creates_databases_with_odd_names() {
    let Some(mut admin) = admin().await else {
        return;
    };
    let long = "đ".repeat(64);
    let names = [
        "ig new",
        "IG `New`.1",
        " ig'\"; DROP TABLE x; --",
        "ig/mới\\",
        &long,
    ];
    forget(&mut admin, &names).await;
    let driver = driver().await;

    for name in names {
        let created = create(&driver, draft(name)).await.unwrap();
        assert_eq!((created.name.as_str(), created.is_protected), (name, false));
        assert_eq!(driver.tables(name, "-").await.unwrap().len(), 0);
        let again = create(&driver, draft(name)).await.unwrap_err();
        assert_eq!(again.code, ErrorCode::DatabaseExists, "{name}");
    }
    let listed = driver.databases().await.unwrap();
    let options = driver.database_options().await.unwrap();
    assert!(!options.ignores_case);
    for name in names {
        assert!(listed.iter().any(|database| database.name == name));
        assert!(options.names.iter().any(|known| known == name));
    }

    for name in ["", "a\0b", "ends ", "😀", &"đ".repeat(65)] {
        let refused = create(&driver, draft(name)).await.unwrap_err();
        assert_eq!(refused.code, ErrorCode::DatabaseNameInvalid, "{name:?}");
    }
    forget(&mut admin, &names).await;
}

#[tokio::test]
async fn creates_a_database_with_every_option() {
    let Some(mut admin) = admin().await else {
        return;
    };
    let names = ["ig_plain", "ig_set", "ig_full", "ig_refused"];
    forget(&mut admin, &names).await;
    let driver = driver().await;
    let options = driver.database_options().await.unwrap();

    create(&driver, draft("ig_plain")).await.unwrap();
    let plain = collation_of(&mut admin, "ig_plain").await;
    assert_eq!(plain, options.default_collation);
    for encoding in &options.encodings {
        let only_set = DatabaseDraft {
            encoding: Some(encoding.name.clone()),
            ..draft("ig_set")
        };
        create(&driver, only_set).await.unwrap();
        let used = Some(collation_of(&mut admin, "ig_set").await);
        assert_eq!(used, encoding.default_collation, "{}", encoding.name);
        forget(&mut admin, &["ig_set"]).await;
    }

    let mut latin = options.collations.iter();
    let latin = latin.find(|collation| collation.name == "latin1_bin");
    assert_eq!(latin.unwrap().encoding.as_deref(), Some("latin1"));
    let has_default = options.collations.iter().any(|collation| {
        collation.name == options.default_collation
            && collation.encoding.as_ref() == Some(&options.default_encoding)
    });
    assert!(has_default);
    let with = |encoding: &str, collation: &str| DatabaseDraft {
        encoding: Some(encoding.to_owned()),
        collation: Some(collation.to_owned()),
        ..draft("ig_full")
    };
    create(&driver, with("latin1", "latin1_bin")).await.unwrap();
    assert_eq!(collation_of(&mut admin, "ig_full").await, "latin1_bin");

    for (encoding, collation) in [
        ("utf8mb4", "latin1_bin"),
        ("nothing", "latin1_bin"),
        ("latin1", "nothing"),
    ] {
        let refused = DatabaseDraft {
            name: "ig_refused".to_owned(),
            ..with(encoding, collation)
        };
        let refused = create(&driver, refused).await.unwrap_err();
        assert_eq!(refused.code, ErrorCode::DatabaseLocaleInvalid, "{encoding}");
    }
    let outdated = ApprovedDatabase {
        draft: draft("ig_refused"),
        expected_statement: "CREATE DATABASE other;".to_owned(),
    };
    let refused = driver.create_database(&outdated).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::DatabaseChanged);
    forget(&mut admin, &names).await;
}

#[tokio::test]
async fn says_when_the_user_may_not_create_databases() {
    let Some(mut admin) = admin().await else {
        return;
    };
    let setup = "DROP USER IF EXISTS ig_plain; CREATE USER ig_plain IDENTIFIED BY 'r'";
    admin.query_drop(setup).await.unwrap();
    let login = Login {
        username: "ig_plain".to_owned(),
        password: "r".to_owned(),
        ..login(None)
    };
    let driver = open(login).await.unwrap().driver.sql().unwrap();

    let refused = create(&driver, draft("ig_denied")).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::DatabaseNotPermitted);
    assert!(refused.message.unwrap().contains("ig_plain"));
    admin.query_drop("DROP USER ig_plain").await.unwrap();
}

fn request(sql: &str) -> QueryRequest {
    QueryRequest {
        query_id: "server".to_owned(),
        schema: None,
        sql: sql.to_owned(),
        row_limit: 1000,
        stop_on_error: true,
        transaction: false,
    }
}

async fn run(driver: &Arc<dyn SqlDriver>, sql: &str) -> QueryResults {
    let answer = driver.run_query(None, &request(sql)).await.unwrap();
    for result in &answer.results {
        assert_eq!(result.error, None, "{}", result.sql);
    }
    answer
}

fn cells(answer: &QueryResults) -> Vec<Option<&str>> {
    let rows = answer.results.last().unwrap().rows.as_ref().unwrap().iter();
    rows.map(|row| row[0].as_ref().map(|cell| cell.text.as_str()))
        .collect()
}

#[tokio::test]
async fn runs_sql_without_a_chosen_database() {
    let Some(mut admin) = admin().await else {
        return;
    };
    forget(&mut admin, &["ig sql"]).await;
    let session = open(login(Some("mysql"))).await.unwrap();
    let driver = session.driver.sql().unwrap();
    assert_eq!(driver.query_place().await.unwrap().database, None);

    let current = run(&driver, "SELECT DATABASE()").await;
    assert_eq!(cells(&current), [None]);
    let script = "CREATE DATABASE `ig sql`; USE `ig sql`; CREATE TABLE t (id int);
        INSERT INTO t VALUES (7); SELECT id FROM t";
    assert_eq!(cells(&run(&driver, script).await), [Some("7")]);
    let elsewhere = run(&driver, "SELECT id FROM `ig sql`.t").await;
    assert_eq!(cells(&elsewhere), [Some("7")]);
    let listed = run(&driver, "SHOW DATABASES").await;
    assert!(cells(&listed).contains(&Some("ig sql")));

    let unplaced = driver.run_query(None, &request("SELECT id FROM t")).await;
    let unplaced = unplaced.unwrap();
    let error = unplaced.results[0].error.as_ref().unwrap();
    assert!(error.message.contains("No database selected"), "{error:?}");
    let explained = ExplainRequest {
        schema: None,
        sql: "SELECT id FROM `ig sql`.t".to_owned(),
        analyze: false,
    };
    assert!(driver.explain(None, &explained).await.is_ok());

    assert_eq!(driver.tables("ig sql", "-").await.unwrap().len(), 1);
    run(&driver, "DROP DATABASE `ig sql`").await;
    let listed = driver.databases().await.unwrap();
    assert!(!listed.iter().any(|database| database.name == "ig sql"));
}

#[tokio::test]
async fn cancels_sql_without_a_chosen_database() {
    let Some(mut admin) = admin().await else {
        return;
    };
    let driver = driver().await;
    let running = driver.clone();
    let slow = "SELECT SLEEP(30), 'ig server level'";
    let task = tokio::spawn(async move { running.run_query(None, &request(slow)).await });
    let count = "SELECT COUNT(*) FROM information_schema.PROCESSLIST
        WHERE INFO LIKE '%ig server level%' AND ID <> CONNECTION_ID()";
    let started = Instant::now();
    for wanted in ["1", "0"] {
        while single(&mut admin, count).await != wanted {
            assert!(started.elapsed() < Duration::from_secs(5), "{wanted}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        driver.cancel_query("server");
    }
    let cancelled = task.await.unwrap().unwrap_err();
    assert_eq!(cancelled.code, ErrorCode::QueryCancelled);
}
