use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use futures_util::StreamExt;
use ig_core::{AppError, ErrorCode, SqlDriver, System, Table, TableKind};
use ig_drivers::{Dialer, Stream};
use mysql_async::prelude::Queryable;
use tokio::{
    net::TcpStream,
    time::{sleep, timeout},
};

use crate::support::{
    Fixture, admin, has_tls, is_mariadb, login, open, open_error, quote, sessions,
};

const SLOW: &str = "CREATE TABLE numbers (i int PRIMARY KEY);
    INSERT INTO numbers WITH RECURSIVE n AS (SELECT 1 AS i UNION ALL SELECT i + 1 FROM n WHERE i < 600)
        SELECT i FROM n;
    CREATE VIEW slow AS SELECT i FROM numbers WHERE sleep(0.1) = 0";

fn find<'a>(tables: &'a [Table], name: &str) -> &'a Table {
    tables.iter().find(|table| table.name == name).unwrap()
}

#[tokio::test]
async fn reports_a_wrong_password_or_user() {
    if admin().await.is_none() {
        return;
    }
    let mut wrong_password = login(None);
    wrong_password.password = "not-the-password".to_owned();
    let mut unknown_user = login(None);
    unknown_user.username = "ig_test_nobody".to_owned();

    for login in [wrong_password, unknown_user] {
        let error = open_error(login).await;

        assert_eq!(error.code, ErrorCode::LoginFailed);
        let message = error.message.unwrap();
        assert!(message.contains("Access denied"), "{message}");
        assert!(!message.contains("not-the-password"));
    }
}

#[tokio::test]
async fn asks_for_a_password_when_the_server_wants_one() {
    if admin().await.is_none() {
        return;
    }
    let mut login = login(None);
    login.password.clear();

    assert_eq!(open_error(login).await.code, ErrorCode::PasswordRequired);
}

#[tokio::test]
async fn reports_a_missing_database() {
    if admin().await.is_none() {
        return;
    }

    let at_login = open_error(login(Some("ig_test_missing"))).await;
    let driver = open(login(None)).await.unwrap().driver.sql().unwrap();
    let later = driver.schemas("ig_test_missing").await.unwrap_err();

    assert_eq!(at_login.code, ErrorCode::DatabaseNotFound);
    assert_eq!(later.code, ErrorCode::DatabaseNotFound);
}

#[tokio::test]
async fn signs_in_with_every_kind_of_password() {
    let Some(mut admin) = admin().await else {
        return;
    };
    let password = r#"mật "khẩu" \ '@:/"#;
    let plugins: &[(&str, &str)] = if is_mariadb() {
        &[
            (
                "native",
                "IDENTIFIED VIA mysql_native_password USING PASSWORD(?)",
            ),
            ("ed25519", "IDENTIFIED VIA ed25519 USING PASSWORD(?)"),
        ]
    } else {
        &[("sha2", "IDENTIFIED WITH caching_sha2_password BY ?")]
    };
    let literal = format!("'{}'", password.replace('\\', r"\\").replace('\'', "''"));

    for (name, identified) in plugins {
        let user = format!("ig_test_{name}");
        let identified = identified.replace('?', &literal);
        if *name == "ed25519" {
            let plugin = format!("INSTALL SONAME 'auth_{name}'");
            if let Err(error) = admin.query_drop(plugin).await {
                println!("{name}: {error}");
            }
        }
        let statement = format!("DROP USER IF EXISTS {user}; CREATE USER {user} {identified}");
        admin.query_drop(statement).await.unwrap();
        let mut login = login(None);
        login.username.clone_from(&user);
        login.password = password.to_owned();

        for _ in 0..2 {
            let session = open(ig_drivers::Login {
                server: login.server.clone(),
                username: login.username.clone(),
                password: login.password.clone(),
                database: None,
            })
            .await;
            let error = session.err();
            assert_eq!(error, None, "{name}");
        }
        login.password.push('x');
        assert_eq!(open_error(login).await.code, ErrorCode::LoginFailed);
        admin.query_drop(format!("DROP USER {user}")).await.unwrap();
    }
}

#[tokio::test]
async fn refuses_a_sign_in_method_it_does_not_have() {
    let Some(mut admin) = admin().await else {
        return;
    };
    if !is_mariadb() {
        return;
    }
    if let Err(error) = admin.query_drop("INSTALL SONAME 'auth_parsec'").await {
        println!("{error}");
        return;
    }
    let setup =
        "CREATE OR REPLACE USER ig_test_parsec IDENTIFIED VIA parsec USING PASSWORD('right')";
    admin.query_drop(setup).await.unwrap();

    for _ in 0..50 {
        let mut login = login(None);
        login.username = "ig_test_parsec".to_owned();
        login.password = "right".to_owned();
        assert_eq!(open_error(login).await.code, ErrorCode::SignInNotSupported);
    }
    open(login(None)).await.unwrap();
    admin.query_drop("DROP USER ig_test_parsec").await.unwrap();
}

#[tokio::test]
async fn signs_in_with_ed25519_every_time() {
    let Some(mut admin) = admin().await else {
        return;
    };
    if !is_mariadb() {
        return;
    }
    if let Err(error) = admin.query_drop("INSTALL SONAME 'auth_ed25519'").await {
        println!("{error}");
    }
    let setup =
        "CREATE OR REPLACE USER ig_test_often IDENTIFIED VIA ed25519 USING PASSWORD('right');
        CREATE OR REPLACE USER ig_test_once IDENTIFIED BY 'right'";
    admin.query_drop(setup).await.unwrap();
    let login_as = |username: &str, password: &str| {
        let mut login = login(None);
        login.username = username.to_owned();
        login.password = password.to_owned();
        login
    };

    let failures: Vec<_> = futures_util::stream::iter(0..2000)
        .map(|_| open(login_as("ig_test_often", "right")))
        .buffer_unordered(8)
        .filter_map(async |session| session.err())
        .collect()
        .await;
    assert_eq!(failures, []);

    let refused_tls = usize::from(!has_tls());
    for (username, connections) in [("ig_test_once", 2), ("ig_test_often", 3)] {
        let dialer = Arc::new(Recorder(AtomicUsize::new(0)));
        let wrong = login_as(username, "wrong");
        let session = ig_drivers::open_through(System::Mysql, wrong, Some(dialer.clone())).await;
        assert_eq!(session.err().unwrap().code, ErrorCode::LoginFailed);
        let made = dialer.0.load(Ordering::Relaxed);
        assert_eq!(made, connections + refused_tls, "{username}");
    }
    let clean = "DROP USER ig_test_often; DROP USER ig_test_once";
    admin.query_drop(clean).await.unwrap();
}

#[tokio::test]
async fn uses_tls_only_when_the_server_offers_it() {
    let Some(mut admin) = admin().await else {
        return;
    };
    let mut login = login(None);
    let statement = format!(
        "DROP USER IF EXISTS ig_test_tls; CREATE USER ig_test_tls IDENTIFIED BY '{}' REQUIRE SSL",
        login.password
    );
    admin.query_drop(statement).await.unwrap();
    login.username = "ig_test_tls".to_owned();

    let error = open(login).await.err();

    let expected = (!has_tls()).then_some(ErrorCode::LoginFailed);
    assert_eq!(error.map(|error| error.code), expected);
    admin.query_drop("DROP USER ig_test_tls").await.unwrap();
}

#[tokio::test]
async fn handles_special_names() {
    let name = "Dữ liệu `x` 'y' \"z\" %_?:a";
    let setup = format!("CREATE TABLE {0} (id int)", quote(name));
    let Some(fixture) = Fixture::new(name, &setup).await else {
        return;
    };
    let driver = &fixture.driver;

    let databases = driver.databases().await.unwrap();
    let schemas = driver.schemas(name).await.unwrap();
    let tables = driver.tables(name, "-").await.unwrap();

    let names: Vec<_> = databases.iter().map(|d| d.name.as_str()).collect();
    assert!(names.contains(&name));
    for hidden in ["information_schema", "mysql", "performance_schema", "sys"] {
        assert!(!names.contains(&hidden), "{hidden}");
    }
    let schemas: Vec<_> = schemas
        .iter()
        .map(|s| (s.name.as_str(), s.table_count, s.is_default))
        .collect();
    assert_eq!(schemas, [("-", 1, true)]);
    assert_eq!(tables[0].name, name);
    assert_eq!(driver.tables(name, "public").await.unwrap(), []);
    fixture.drop().await;
}

#[tokio::test]
async fn shows_only_databases_the_user_may_see() {
    let Some(mut fixture) = Fixture::new("ig_test_seen", "CREATE TABLE t (id int)").await else {
        return;
    };
    let mut login = login(None);
    let statement = format!(
        "DROP USER IF EXISTS ig_test_limited;
        CREATE USER ig_test_limited IDENTIFIED BY '{}';
        GRANT SELECT ON ig_test_seen.t TO ig_test_limited",
        login.password
    );
    fixture.run(&statement).await;
    login.username = "ig_test_limited".to_owned();
    let driver = open(login).await.unwrap().driver.sql().unwrap();

    let databases = driver.databases().await.unwrap();
    let denied = driver.schemas("mysql").await.unwrap_err();

    let names: Vec<_> = databases.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["ig_test_seen"]);
    assert_eq!(denied.code, ErrorCode::QueryFailed);
    assert!(denied.message.unwrap().contains("Access denied"));
    let table = fixture.table("t");
    assert_eq!(driver.count_rows(table, &[]).await.unwrap().count, 0);
    assert_eq!(driver.structure(table).await.unwrap().columns.len(), 1);
    drop(driver);
    fixture.run("DROP USER ig_test_limited").await;
    fixture.drop().await;
}

#[tokio::test]
async fn measures_every_database() {
    let setup = "CREATE TABLE a (id int PRIMARY KEY, note text, KEY (note(10)));
        CREATE TABLE b (id int PRIMARY KEY);
        CREATE VIEW c AS SELECT * FROM a";
    let Some(mut full) = Fixture::new("ig_test_Size", setup).await else {
        return;
    };
    let empty = Fixture::new("ig_test_size", "").await.unwrap();
    let only_view = "CREATE VIEW v AS SELECT 1 AS one";
    let view = Fixture::new("ig_test_size `x`", only_view).await.unwrap();
    let sum = "SELECT SUM(DATA_LENGTH + INDEX_LENGTH) FROM information_schema.TABLES
        WHERE BINARY TABLE_SCHEMA = 'ig_test_Size'";
    let expected: i64 = full.single(sum).await.parse().unwrap();

    let sizes = full.driver.database_sizes().await.unwrap();

    let databases = full.driver.databases().await.unwrap();
    let size_of = |name: &str| {
        let size = sizes.iter().find(|size| size.name == name);
        size.unwrap().size_bytes
    };
    assert!(expected >= 3 * 16384);
    assert_eq!(size_of("ig_test_Size"), Some(expected));
    assert_eq!(size_of("ig_test_size"), Some(0));
    assert_eq!(size_of("ig_test_size `x`"), Some(0));
    for name in ["ig_test_Size", "ig_test_size", "ig_test_size `x`"] {
        assert!(databases.iter().any(|database| database.name == name));
    }
    assert!(!sizes.iter().any(|size| size.name == "mysql"));
    for fixture in [full, empty, view] {
        fixture.drop().await;
    }
}

async fn names(driver: &Arc<dyn SqlDriver>) -> Vec<String> {
    let databases = driver.databases().await.unwrap();
    databases.into_iter().map(|d| d.name).collect()
}

#[tokio::test]
async fn deletes_exactly_the_named_database() {
    let Some(home) = Fixture::new("ig_test_drop_home", "").await else {
        return;
    };
    let mut admin = admin().await.unwrap();
    let wanted = [
        r"\",
        "ig_test_drop `b`",
        "ig_test_drop",
        "ig_test_drop'; --",
    ];
    let kept = ["ig_test_DROP", "ig_test_drop_1", "ig_test_dro"];
    for name in wanted.into_iter().chain(kept) {
        let create = format!(
            "CREATE DATABASE {0}; CREATE TABLE {0}.t (id int)",
            quote(name)
        );
        admin.query_drop(create).await.unwrap();
    }
    let driver = &home.driver;

    let prefix = driver.delete_database("ig_test_d", true).await;
    assert_eq!(prefix.unwrap_err().code, ErrorCode::DatabaseNotFound);
    for name in wanted {
        driver.tables(name, "-").await.unwrap();
        driver.delete_database(name, false).await.unwrap();
    }

    let left = names(driver).await;
    assert!(wanted.iter().all(|name| left.iter().all(|l| l != name)));
    assert!(kept.iter().all(|name| left.iter().any(|l| l == name)));
    for name in [
        "mysql",
        "sys",
        "information_schema",
        "performance_schema",
        "MySQL",
    ] {
        let refused = driver.delete_database(name, true).await.unwrap_err();
        assert_eq!(refused.code, ErrorCode::DatabaseProtected, "{name}");
    }
    for name in kept {
        let statement = format!("DROP DATABASE {}", quote(name));
        admin.query_drop(statement).await.unwrap();
    }
    home.drop().await;
}

#[tokio::test]
async fn deletes_a_database_in_use_only_when_told_to() {
    let Some(mut home) = Fixture::new("ig_test_drop_home2", "").await else {
        return;
    };
    let name = "ig_test_drop_used";
    let used = Fixture::new(name, "CREATE TABLE t (id int)").await.unwrap();
    let Fixture {
        admin: mut other,
        driver: other_driver,
        ..
    } = used;
    drop(other_driver);

    let mut refused = home.driver.delete_database(name, false).await.unwrap_err();
    for _ in 0..20 {
        if refused.connections == Some(1) {
            break;
        }
        refused = home.driver.delete_database(name, false).await.unwrap_err();
    }

    assert_eq!(refused.code, ErrorCode::DatabaseInUse);
    assert_eq!(refused.connections, Some(1));
    other.query_drop("SELECT * FROM t").await.unwrap();
    home.driver.delete_database(name, true).await.unwrap();
    assert!(other.query_drop("DO 1").await.is_err());
    assert!(!names(&home.driver).await.iter().any(|n| n == name));

    let limited = ["SELECT ON ig_test_drop_home2.*"];
    let limited = home.open_as("ig_test_drop_user", &limited).await;
    let refused = limited.driver.delete_database("ig_test_drop_home2", true);
    assert_eq!(refused.await.unwrap_err().code, ErrorCode::QueryFailed);
    assert!(
        names(&home.driver)
            .await
            .iter()
            .any(|n| n == "ig_test_drop_home2")
    );
    drop(limited);
    home.run("DROP USER ig_test_drop_user").await;
    home.drop().await;
}

#[tokio::test]
async fn keeps_working_after_its_login_database_is_deleted() {
    let name = "ig_test_drop_login";
    let Some(Fixture {
        mut admin, driver, ..
    }) = Fixture::new(name, "CREATE TABLE t (id int)").await
    else {
        return;
    };
    admin.query_drop("USE mysql").await.unwrap();

    driver.delete_database(name, false).await.unwrap();

    assert!(!names(&driver).await.iter().any(|n| n == name));
    driver.database_sizes().await.unwrap();
    let gone = driver.tables(name, "-").await.unwrap_err();
    assert_eq!(gone.code, ErrorCode::DatabaseNotFound);
    let again = driver.delete_database(name, false).await.unwrap_err();
    assert_eq!(again.code, ErrorCode::DatabaseNotFound);
}

#[tokio::test]
async fn describes_every_kind_of_table() {
    let setup =
        "CREATE TABLE plain (id int AUTO_INCREMENT PRIMARY KEY, note text) COMMENT 'Ghi chú';
        INSERT INTO plain (note)
            WITH RECURSIVE n AS (SELECT 1 AS i UNION ALL SELECT i + 1 FROM n WHERE i < 1000)
            SELECT repeat('x', 100) FROM n;
        CREATE TABLE parent (id int PRIMARY KEY) PARTITION BY RANGE (id)
            (PARTITION low VALUES LESS THAN (500), PARTITION high VALUES LESS THAN MAXVALUE);
        CREATE VIEW plain_view AS SELECT * FROM plain;
        ANALYZE TABLE plain, parent";
    let Some(mut fixture) = Fixture::new("ig_test_kinds", setup).await else {
        return;
    };
    if is_mariadb() {
        fixture
            .run(
                "CREATE SEQUENCE not_a_table; CREATE TABLE history (id int) WITH SYSTEM VERSIONING",
            )
            .await;
    }

    let driver = &fixture.driver;
    let tables = driver.tables("ig_test_kinds", "-").await.unwrap();
    let schemas = driver.schemas("ig_test_kinds").await.unwrap();

    let kinds: Vec<_> = tables
        .iter()
        .filter(|table| table.name != "history")
        .map(|table| (table.name.as_str(), table.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("parent", TableKind::PartitionedTable),
            ("plain", TableKind::Table),
            ("plain_view", TableKind::View),
        ]
    );
    assert_eq!(schemas[0].table_count, tables.len() as i64);
    if is_mariadb() {
        assert_eq!(find(&tables, "history").kind, TableKind::Table);
    }
    let plain = find(&tables, "plain");
    assert_eq!(plain.comment.as_deref(), Some("Ghi chú"));
    let estimate = plain.row_estimate.unwrap();
    assert!((900..=1100).contains(&estimate), "{estimate}");
    let (data, index) = (plain.data_bytes.unwrap(), plain.index_bytes.unwrap());
    assert!(data > 100_000);
    assert_eq!(plain.total_bytes, Some(data + index));
    let view = find(&tables, "plain_view");
    assert_eq!(
        (view.comment.as_ref(), view.row_estimate, view.total_bytes),
        (None, None, None)
    );
    fixture.drop().await;
}

#[tokio::test]
async fn reconnects_after_the_server_closes_the_session() {
    let Some(mut fixture) = Fixture::new("ig_test_lost", SLOW).await else {
        return;
    };
    let database = "ig_test_lost";
    let driver = fixture.driver.clone();
    let slow = ig_core::TablePath {
        database,
        schema: "-",
        table: "slow",
    };
    let search = crate::rows::everything();
    let (interrupted, killed) = tokio::join!(driver.search_rows(slow, &search), async {
        sleep(Duration::from_millis(500)).await;
        kill_sessions(&mut fixture).await
    });

    assert_eq!(killed, 1);
    assert_eq!(interrupted.unwrap_err().code, ErrorCode::ConnectionLost);
    assert_eq!(driver.tables(database, "-").await.unwrap().len(), 2);

    let started = Instant::now();
    while sessions(&mut fixture.admin, database).await.len() > 1 {
        assert!(started.elapsed() < Duration::from_secs(3), "still there");
        sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(kill_sessions(&mut fixture).await, 1);
    sleep(Duration::from_millis(100)).await;
    assert_eq!(driver.tables(database, "-").await.unwrap().len(), 2);
    fixture.drop().await;
}

async fn kill_sessions(fixture: &mut Fixture) -> usize {
    let ids = sessions(&mut fixture.admin, &fixture.database).await;
    for id in &ids {
        fixture.run(&format!("KILL {id}")).await;
    }
    ids.len()
}

#[tokio::test]
async fn lists_300_tables_in_under_a_second() {
    let setup: Vec<_> = (1..=300)
        .map(|i| format!("CREATE TABLE table_{i} (id int PRIMARY KEY, note text)"))
        .collect();
    let Some(fixture) = Fixture::new("ig_test_many", &setup.join(";")).await else {
        return;
    };

    let started = Instant::now();
    let tables = fixture.driver.tables("ig_test_many", "-").await.unwrap();
    let elapsed = started.elapsed();

    assert_eq!(tables.len(), 300);
    assert!(elapsed < Duration::from_secs(1), "{elapsed:?}");
    fixture.drop().await;
}

struct Recorder(AtomicUsize);

#[async_trait]
impl Dialer for Recorder {
    async fn dial(&self, host: &str, port: u16) -> Result<Stream, AppError> {
        self.0.fetch_add(1, Ordering::Relaxed);
        sleep(Duration::from_millis(300)).await;
        let stream = TcpStream::connect((host, port)).await;
        stream
            .map(Stream::new)
            .map_err(|_| ErrorCode::SshUnreachable.into())
    }
}

#[tokio::test]
async fn sends_everything_through_the_dialer() {
    let database = "ig_test_dialer";
    let Some(mut fixture) = Fixture::new(database, SLOW).await else {
        return;
    };
    fixture.driver = {
        let other = open(login(None)).await.unwrap();
        other.driver.sql().unwrap()
    };
    let dialer = Arc::new(Recorder(AtomicUsize::new(0)));
    let session =
        ig_drivers::open_through(System::Mysql, login(Some(database)), Some(dialer.clone()))
            .await
            .unwrap();
    let driver = session.driver.sql().unwrap();
    let dials = || dialer.0.load(Ordering::Relaxed);
    let at_login = if has_tls() { 1 } else { 2 };

    assert_eq!(driver.schemas(database).await.unwrap().len(), 1);
    assert_eq!(dials(), at_login);
    let wait = async || {
        let started = Instant::now();
        driver.wait_until_connected().await;
        started.elapsed()
    };
    assert!(wait().await < Duration::from_millis(50));

    kill_sessions(&mut fixture).await;
    sleep(Duration::from_millis(100)).await;
    let (schemas, waited) = tokio::join!(driver.schemas(database), async {
        sleep(Duration::from_millis(100)).await;
        wait().await
    });
    assert_eq!(schemas.unwrap().len(), 1);
    assert!(waited > Duration::from_millis(100), "{waited:?}");
    assert_eq!(dials(), at_login + 1);

    let counting = driver.count_rows(fixture.table("slow"), &[]);
    assert!(timeout(Duration::from_secs(1), counting).await.is_err());
    for _ in 0..40 {
        if sessions(&mut fixture.admin, database).await.is_empty() {
            assert_eq!(dials(), at_login + 2);
            drop(driver);
            return fixture.drop().await;
        }
        sleep(Duration::from_millis(50)).await;
    }
    panic!("the abandoned query is still running");
}
