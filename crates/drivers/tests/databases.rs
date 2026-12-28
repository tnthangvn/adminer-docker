mod support;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use ig_core::{
    ApprovedDatabase, Database, DatabaseDraft, ErrorCode, ExplainRequest, QueryRequest,
    QueryResults, SqlDriver,
};
use ig_drivers::Login;
use support::{Server, open, quote};

fn draft(name: &str) -> DatabaseDraft {
    DatabaseDraft {
        name: name.to_owned(),
        ..DatabaseDraft::default()
    }
}

fn some(text: &str) -> Option<String> {
    Some(text.to_owned())
}

async fn create(
    driver: &Arc<dyn SqlDriver>,
    draft: DatabaseDraft,
) -> Result<Database, ig_core::AppError> {
    let expected_statement = driver.preview_database(&draft).await?.statement;
    let approved = ApprovedDatabase {
        draft,
        expected_statement,
    };
    driver.create_database(&approved).await
}

async fn forget(server: &Server, names: &[&str]) {
    for name in names {
        let drop = format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", quote(name));
        server.admin.batch_execute(&drop).await.unwrap();
    }
}

async fn described(server: &Server, name: &str) -> [String; 4] {
    let query = "SELECT pg_get_userbyid(datdba)::text, pg_encoding_to_char(encoding)::text,
        datcollate::text, datctype::text FROM pg_database WHERE datname = $1";
    let row = server.admin.query_one(query, &[&name]).await.unwrap();
    [0, 1, 2, 3].map(|index| row.get(index))
}

#[tokio::test]
async fn creates_databases_with_odd_names() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let long = "đ".repeat(31);
    let names = [
        "ig new",
        "IG \"New\".1",
        " ig'; DROP TABLE x; --",
        "ig/mới\\😀",
        &long,
    ];
    forget(&server, &names).await;
    let driver = server.driver("postgres").await;

    for name in names {
        let created = create(&driver, draft(name)).await.unwrap();
        assert_eq!((created.name.as_str(), created.is_protected), (name, false));
        assert_eq!(driver.schemas(name).await.unwrap()[0].name, "public");
        let again = create(&driver, draft(name)).await.unwrap_err();
        assert_eq!(again.code, ErrorCode::DatabaseExists, "{name}");
    }
    let listed = driver.databases().await.unwrap();
    let options = driver.database_options().await.unwrap();
    for name in names {
        assert!(listed.iter().any(|database| database.name == name));
        assert!(options.names.iter().any(|known| known == name));
    }

    for name in ["", "a\0b", &"đ".repeat(32)] {
        let refused = create(&driver, draft(name)).await.unwrap_err();
        assert_eq!(refused.code, ErrorCode::DatabaseNameInvalid, "{name:?}");
    }
    forget(&server, &names).await;
}

#[tokio::test]
async fn creates_a_database_with_every_option() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let names = ["ig_options", "ig_latin", "ig_changed"];
    forget(&server, &names).await;
    let role = "DROP ROLE IF EXISTS \"ig Owner\"; CREATE ROLE \"ig Owner\"";
    server.admin.batch_execute(role).await.unwrap();
    let driver = server.driver("postgres").await;

    let options = driver.database_options().await.unwrap();
    assert!(options.owners.iter().any(|owner| owner == "ig Owner"));
    assert!(!options.owners.iter().any(|owner| owner.starts_with("pg_")));
    assert_eq!(options.default_owner.as_deref(), Some("postgres"));
    assert_eq!(options.default_template.as_deref(), Some("template1"));
    let templates: Vec<_> = options.templates.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(templates[..2], ["template0", "template1"]);
    let [_, encoding, collation, _] = described(&server, "template1").await;
    assert_eq!(options.default_encoding, encoding);
    assert_eq!(options.default_collation, collation);
    let encodings: Vec<_> = options.encodings.iter().map(|e| e.name.as_str()).collect();
    assert!(encodings.contains(&"UTF8") && encodings.contains(&"LATIN1"));
    assert!(!encodings.contains(&"SJIS") && !encodings.contains(&"GBK"));
    let mut anywhere = options.collations.iter().filter(|c| c.encoding.is_none());
    assert!(anywhere.any(|collation| collation.name == "C"));

    let full = DatabaseDraft {
        owner: some("ig Owner"),
        encoding: some("LATIN1"),
        collation: some("C"),
        ctype: some("POSIX"),
        ..draft("ig_latin")
    };
    create(&driver, full).await.unwrap();
    let latin = described(&server, "ig_latin").await;
    assert_eq!(latin, ["ig Owner", "LATIN1", "C", "C"]);

    let missing = DatabaseDraft {
        collation: some("no such locale/"),
        ..draft("ig_options")
    };
    let mismatch = DatabaseDraft {
        encoding: some("LATIN1"),
        template: some("template1"),
        ..draft("ig_options")
    };
    let version = server.admin.query_one("SELECT version()", &[]).await;
    let takes_any_locale = version.unwrap().get::<_, String>(0).contains("musl");
    let refused = [Some(mismatch), (!takes_any_locale).then_some(missing)];
    for refused in refused.into_iter().flatten() {
        let refused = create(&driver, refused).await.unwrap_err();
        assert_eq!(refused.code, ErrorCode::DatabaseLocaleInvalid);
        assert!(refused.message.is_some());
    }

    let outdated = ApprovedDatabase {
        draft: draft("ig_changed"),
        expected_statement: "CREATE DATABASE other;".to_owned(),
    };
    let refused = driver.create_database(&outdated).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::DatabaseChanged);

    forget(&server, &names).await;
    let drop = "DROP ROLE \"ig Owner\"";
    server.admin.batch_execute(drop).await.unwrap();
}

#[tokio::test]
async fn copies_a_template_that_only_the_app_has_open() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let names = ["ig_copy", "ig_copy_2"];
    forget(&server, &names).await;
    let base = server.create_database("ig_base").await;
    base.batch_execute("CREATE TABLE kept (id int)")
        .await
        .unwrap();
    let driver = server.driver("ig_base").await;
    let copy = |name: &str| DatabaseDraft {
        template: some("ig_base"),
        ..draft(name)
    };

    let refused = create(&driver, copy("ig_copy")).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::DatabaseTemplateInUse);
    drop(base);

    assert_eq!(driver.tables("ig_base", "public").await.unwrap().len(), 1);
    create(&driver, copy("ig_copy_2")).await.unwrap();
    assert_eq!(driver.tables("ig_copy_2", "public").await.unwrap().len(), 1);
    assert_eq!(driver.tables("ig_base", "public").await.unwrap().len(), 1);
    forget(&server, &names).await;
    server.drop_database("ig_base").await;
}

#[tokio::test]
async fn says_when_the_user_may_not_create_databases() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let setup = "DROP ROLE IF EXISTS ig_plain; CREATE ROLE ig_plain LOGIN PASSWORD 'r'";
    server.admin.batch_execute(setup).await.unwrap();
    let login = Login {
        username: "ig_plain".to_owned(),
        password: "r".to_owned(),
        ..server.login(None)
    };
    let driver = open(login).await.unwrap().driver.sql().unwrap();

    let options = driver.database_options().await.unwrap();
    assert_eq!(options.owners, ["ig_plain"]);
    let refused = create(&driver, draft("ig_denied")).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::DatabaseNotPermitted);
    assert!(refused.message.unwrap().contains("permission denied"));
    drop(driver);
    server
        .admin
        .batch_execute("DROP ROLE ig_plain")
        .await
        .unwrap();
}

fn request(sql: &str) -> QueryRequest {
    QueryRequest {
        query_id: "server".to_owned(),
        schema: None,
        sql: sql.to_owned(),
        row_limit: 100,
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

fn first_cell(answer: &QueryResults) -> &str {
    let rows = answer.results.last().unwrap().rows.as_ref().unwrap();
    &rows[0][0].as_ref().unwrap().text
}

#[tokio::test]
async fn runs_sql_without_a_chosen_database() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    forget(&server, &["ig sql", "ig sql 2"]).await;
    server
        .admin
        .batch_execute("DROP ROLE IF EXISTS ig_sql")
        .await
        .unwrap();
    server.create_database("ig_login").await;
    let driver = server.driver("ig_login").await;

    let place = driver.query_place().await.unwrap();
    assert_eq!(place.database.as_deref(), Some("ig_login"));
    let current = run(&driver, "SELECT current_database()").await;
    assert_eq!(first_cell(&current), "ig_login");
    let path = run(&driver, "SHOW search_path").await;
    assert_eq!(first_cell(&path), "\"$user\", public");

    let created = run(
        &driver,
        "CREATE ROLE ig_sql; CREATE DATABASE \"ig sql\" OWNER ig_sql",
    );
    assert!(!created.await.open_transaction);
    assert_eq!(driver.schemas("ig sql").await.unwrap().len(), 1);
    assert_eq!(driver.tables("ig sql", "public").await.unwrap().len(), 0);
    let renamed = "ALTER DATABASE \"ig sql\" RENAME TO \"ig sql 2\"";
    run(&driver, renamed).await;
    assert_eq!(driver.schemas("ig sql 2").await.unwrap().len(), 1);
    run(&driver, "DROP DATABASE \"ig sql 2\"; DROP ROLE ig_sql").await;
    let listed = driver.databases().await.unwrap();
    assert!(
        !listed
            .iter()
            .any(|database| database.name.starts_with("ig sql"))
    );

    let wrapped = QueryRequest {
        transaction: true,
        ..request("CREATE DATABASE \"ig sql\"")
    };
    let refused = driver.run_query(None, &wrapped).await.unwrap();
    let error = refused.results[0].error.as_ref().unwrap();
    assert!(error.message.contains("transaction block"), "{error:?}");

    let explained = ExplainRequest {
        schema: None,
        sql: "SELECT 1".to_owned(),
        analyze: false,
    };
    let plan = driver.explain(None, &explained).await.unwrap().plan;
    assert!(plan.starts_with("Result"), "{plan}");

    server.drop_database("ig_login").await;
    let place = driver.query_place().await.unwrap();
    assert_eq!(place.database.as_deref(), Some("postgres"));
    let current = run(&driver, "SELECT current_database()").await;
    assert_eq!(first_cell(&current), "postgres");
}

#[tokio::test]
async fn cancels_sql_without_a_chosen_database() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let driver = server.driver("postgres").await;
    let running = driver.clone();
    let slow = "SELECT pg_sleep(30), 'ig server level'";
    let task = tokio::spawn(async move { running.run_query(None, &request(slow)).await });
    let count = "SELECT count(*) FROM pg_stat_activity
        WHERE state = 'active' AND query LIKE '%ig server level%' AND pid <> pg_backend_pid()";
    let started = Instant::now();
    for wanted in [1_i64, 0] {
        loop {
            let row = server.admin.query_one(count, &[]).await.unwrap();
            if row.get::<_, i64>(0) == wanted {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(5), "{wanted}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        driver.cancel_query("server");
    }
    let cancelled = task.await.unwrap().unwrap_err();
    assert_eq!(cancelled.code, ErrorCode::QueryCancelled);
}
