mod support;

use std::{
    env,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use ig_core::{AppError, ErrorCode, SqlDriver, System, Table, TableKind, TablePath};
use ig_drivers::{Dialer, Login, Stream};
use support::{Server, open, open_error, quote};
use tokio::{net::TcpStream, process::Command, time::timeout};

fn find<'a>(tables: &'a [Table], name: &str) -> &'a Table {
    tables.iter().find(|table| table.name == name).unwrap()
}

#[tokio::test]
async fn reports_a_wrong_password_or_user() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let mut wrong_password = server.login(None);
    wrong_password.password = "not-the-password".to_owned();
    let mut unknown_user = server.login(None);
    unknown_user.username = "ig_test_nobody".to_owned();

    for login in [wrong_password, unknown_user] {
        let error = open_error(login).await;

        assert_eq!(error.code, ErrorCode::LoginFailed);
        let message = error.message.unwrap();
        assert!(message.contains("authentication failed"), "{message}");
        assert!(!message.contains("not-the-password"));
    }
}

#[tokio::test]
async fn reports_a_missing_database() {
    let Some(server) = Server::from_env().await else {
        return;
    };

    let at_login = open_error(server.login(Some("ig_test_missing"))).await;
    let driver = server.driver("postgres").await;
    let later = driver.schemas("ig_test_missing").await.unwrap_err();

    assert_eq!(at_login.code, ErrorCode::DatabaseNotFound);
    assert_eq!(later.code, ErrorCode::DatabaseNotFound);
}

#[tokio::test]
async fn picks_a_database_when_none_is_given() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let password = server.login(None).password;
    let cases = [
        ("ig_test_role_alone", "postgres"),
        ("ig_test_role_owner", "ig_test_role_owner"),
    ];

    for (role, expected) in cases {
        if role == expected {
            server.create_database(role).await;
        }
        let statement = format!("CREATE ROLE {role} LOGIN PASSWORD '{password}'");
        server.admin.batch_execute(&statement).await.unwrap();
        let mut login = server.login(None);
        login.username = role.to_owned();

        let _session = open(login).await.unwrap();

        let query = "SELECT datname FROM pg_stat_activity WHERE usename = $1";
        let row = server.admin.query_one(query, &[&role]).await.unwrap();
        assert_eq!(row.get::<_, &str>(0), expected);
    }
}

#[tokio::test]
async fn handles_special_names() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let name = r#"Dữ liệu "x" 'y' %_/\"#;
    let client = server.create_database(name).await;
    client
        .batch_execute(&format!(
            "CREATE SCHEMA {0}; CREATE TABLE {0}.{0} (id int)",
            quote(name)
        ))
        .await
        .unwrap();

    let driver = server.driver(name).await;
    let databases = driver.databases().await.unwrap();
    let schemas = driver.schemas(name).await.unwrap();
    let tables = driver.tables(name, name).await.unwrap();

    let names: Vec<_> = databases.iter().map(|d| d.name.as_str()).collect();
    assert!(names.contains(&name));
    assert!(names.is_sorted());
    assert!(!names.contains(&"template0") && !names.contains(&"template1"));
    assert_eq!(schemas[0].name, name);
    assert_eq!(schemas[0].table_count, 1);
    assert_eq!(tables[0].name, name);
    server.drop_database(name).await;
}

async fn run_in_container(script: &str) {
    let container = env::var("TEST_POSTGRES_CONTAINER").unwrap();
    let status = Command::new("docker")
        .args(["exec", "--user", "postgres", &container, "sh", "-euc"])
        .arg(script)
        .status()
        .await
        .unwrap();
    assert!(status.success(), "{script}");
}

#[tokio::test]
async fn measures_databases_even_when_one_cannot_be_read() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let (full, broken, closed) = (r"ig_test_size \", "ig_test_size_bad", "ig_test_size_no");
    let client = server.create_database(full).await;
    client
        .batch_execute("CREATE TABLE t AS SELECT repeat('x', 100) FROM generate_series(1, 9999)")
        .await
        .unwrap();
    server.create_database(broken).await;
    server.create_database(closed).await;
    let login = server.login(Some("postgres"));
    let setup = format!(
        "REVOKE CONNECT ON DATABASE {closed} FROM PUBLIC;
        DROP ROLE IF EXISTS ig_test_size_role;
        CREATE ROLE ig_test_size_role LOGIN PASSWORD '{}'",
        login.password
    );
    server.admin.batch_execute(&setup).await.unwrap();
    let query = "SELECT oid FROM pg_database WHERE datname = $1";
    let row = server.admin.query_one(query, &[&broken]).await.unwrap();
    let loop_link = format!("\"$PGDATA\"/base/{}/loop", row.get::<_, u32>(0));
    run_in_container(&format!("ln -s loop {loop_link}")).await;
    let session = open(Login {
        username: "ig_test_size_role".to_owned(),
        ..login
    });
    let driver = session.await.unwrap().driver.sql().unwrap();

    let sizes = driver.database_sizes().await.unwrap();

    run_in_container(&format!("rm {loop_link}")).await;
    let size_of = |name: &str| {
        let size = sizes.iter().find(|size| size.name == name);
        size.map(|size| size.size_bytes)
    };
    assert!(size_of(full).unwrap().unwrap() > 1_000_000);
    assert_eq!(size_of(broken), Some(None));
    assert_eq!(size_of(closed), None);
    assert!(size_of("postgres").unwrap().is_some());
    assert_eq!(size_of("template1"), None);
    let again = driver.database_sizes().await.unwrap();
    assert!(
        again
            .iter()
            .any(|size| size.name == broken && size.size_bytes.is_some())
    );
    drop(driver);
    for name in [full, broken, closed] {
        server.drop_database(name).await;
    }
    let drop_role = "DROP ROLE ig_test_size_role";
    server.admin.batch_execute(drop_role).await.unwrap();
}

async fn names(driver: &Arc<dyn SqlDriver>) -> Vec<String> {
    let databases = driver.databases().await.unwrap();
    databases.into_iter().map(|d| d.name).collect()
}

#[tokio::test]
async fn deletes_exactly_the_named_database() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let longest = "ig_test_drop_".to_owned() + &"x".repeat(50);
    let (wanted, kept) = (
        [
            r"\",
            "ig_test_drop \"b\"",
            "ig_test_drop",
            "ig_test_drop'; --",
        ],
        ["ig_test_DROP", "ig_test_drop_1", "ig_test_dro", &longest],
    );
    for name in wanted.into_iter().chain(kept) {
        server.create_database(name).await;
    }
    let driver = server.driver("postgres").await;

    let too_long = driver.delete_database(&format!("{longest}y"), true).await;
    let prefix = driver.delete_database("ig_test_d", true).await;
    assert_eq!(too_long.unwrap_err().code, ErrorCode::DatabaseNotFound);
    assert_eq!(prefix.unwrap_err().code, ErrorCode::DatabaseNotFound);
    for name in wanted {
        driver.schemas(name).await.unwrap();
        driver.delete_database(name, false).await.unwrap();
    }

    let left = names(&driver).await;
    assert!(wanted.iter().all(|name| left.iter().all(|l| l != name)));
    assert!(kept.iter().all(|name| left.iter().any(|l| l == name)));
    let gone = driver.schemas("ig_test_drop").await.unwrap_err();
    assert_eq!(gone.code, ErrorCode::DatabaseNotFound);
    for name in kept {
        server.drop_database(name).await;
    }
}

#[tokio::test]
async fn deletes_a_database_in_use_only_when_told_to() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let name = "ig_test_drop_used";
    let client = server.create_database(name).await;
    let driver = server.driver("postgres").await;
    driver.schemas(name).await.unwrap();

    let refused = driver.delete_database(name, false).await.unwrap_err();

    assert_eq!(refused.code, ErrorCode::DatabaseInUse);
    assert_eq!(refused.connections, Some(1));
    client.batch_execute("SELECT 1").await.unwrap();
    assert_eq!(driver.schemas(name).await.unwrap().len(), 1);
    driver.delete_database(name, true).await.unwrap();
    assert!(client.batch_execute("SELECT 1").await.is_err());
    assert!(!names(&driver).await.iter().any(|n| n == name));
}

#[tokio::test]
async fn no_request_reopens_a_database_while_it_is_deleted() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let name = "ig_test_drop_busy";
    let _client = server.create_database(name).await;
    let driver = server.driver("postgres").await;
    let deleting = tokio::spawn({
        let driver = driver.clone();
        async move { driver.delete_database(name, false).await }
    });
    tokio::time::sleep(Duration::from_millis(500)).await;

    let started = Instant::now();
    let schemas = driver.schemas(name).await.unwrap();

    assert!(started.elapsed() > Duration::from_secs(2));
    assert_eq!(schemas.len(), 1);
    let refused = deleting.await.unwrap().unwrap_err();
    assert_eq!(refused.connections, Some(1));
    driver.delete_database(name, true).await.unwrap();
}

#[tokio::test]
async fn keeps_working_after_its_login_database_is_deleted() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let name = "ig_test_drop_login";
    drop(server.create_database(name).await);
    let driver = server.driver(name).await;

    driver.delete_database(name, false).await.unwrap();

    assert!(!names(&driver).await.iter().any(|n| n == name));
    assert!(!driver.database_sizes().await.unwrap().is_empty());
    let again = driver.delete_database(name, false).await.unwrap_err();
    assert_eq!(again.code, ErrorCode::DatabaseNotFound);
}

#[tokio::test]
async fn refuses_protected_databases_and_users_without_rights() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let (template, foreign) = ("ig_test_drop_template", "ig_test_drop_foreign");
    for name in [template, foreign] {
        drop(server.create_database(name).await);
    }
    let login = server.login(Some("postgres"));
    let setup = format!(
        "ALTER DATABASE {template} IS_TEMPLATE true;
        DROP ROLE IF EXISTS ig_test_drop_role;
        CREATE ROLE ig_test_drop_role LOGIN PASSWORD '{}'",
        login.password
    );
    server.admin.batch_execute(&setup).await.unwrap();
    let driver = server.driver("postgres").await;

    for name in ["postgres", "template0", "template1", template] {
        let refused = driver.delete_database(name, true).await.unwrap_err();
        assert_eq!(refused.code, ErrorCode::DatabaseProtected, "{name}");
    }
    let databases = driver.databases().await.unwrap();
    for (name, is_protected) in [("postgres", true), (foreign, false)] {
        let database = databases.iter().find(|d| d.name == name).unwrap();
        assert_eq!(database.is_protected, is_protected, "{name}");
    }

    let limited = open(Login {
        username: "ig_test_drop_role".to_owned(),
        ..login
    });
    let limited = limited.await.unwrap().driver.sql().unwrap();
    let refused = limited.delete_database(foreign, true).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::QueryFailed);
    assert!(refused.message.unwrap().contains("must be owner"));
    assert!(names(&driver).await.iter().any(|n| n == foreign));

    drop(limited);
    let cleanup = format!("ALTER DATABASE {template} IS_TEMPLATE false");
    server.admin.batch_execute(&cleanup).await.unwrap();
    for name in [template, foreign] {
        server.drop_database(name).await;
    }
    let drop_role = "DROP ROLE ig_test_drop_role";
    server.admin.batch_execute(drop_role).await.unwrap();
}

#[tokio::test]
async fn describes_every_kind_of_table() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let name = "ig_test_kinds";
    let client = server.create_database(name).await;
    client
        .batch_execute(
            "CREATE TABLE plain (id int PRIMARY KEY, note text);
            INSERT INTO plain SELECT i, repeat('x', 100) FROM generate_series(1, 1000) i;
            COMMENT ON TABLE plain IS 'Ghi chú';
            CREATE TABLE fresh (id int) WITH (autovacuum_enabled = false);
            CREATE TABLE parent (id int PRIMARY KEY) PARTITION BY RANGE (id);
            CREATE TABLE parent_low PARTITION OF parent FOR VALUES FROM (0) TO (500);
            CREATE TABLE parent_high PARTITION OF parent FOR VALUES FROM (500) TO (1000)
                PARTITION BY RANGE (id);
            CREATE TABLE parent_high_leaf PARTITION OF parent_high FOR VALUES FROM (500) TO (1000);
            INSERT INTO parent SELECT i FROM generate_series(0, 999) i;
            CREATE VIEW plain_view AS SELECT * FROM plain;
            CREATE MATERIALIZED VIEW plain_copy AS SELECT * FROM plain;
            CREATE FOREIGN DATA WRAPPER ig_wrapper;
            CREATE SERVER ig_server FOREIGN DATA WRAPPER ig_wrapper;
            CREATE FOREIGN TABLE remote (id int) SERVER ig_server;
            CREATE SEQUENCE not_a_table;
            ANALYZE plain; ANALYZE parent; ANALYZE plain_copy",
        )
        .await
        .unwrap();
    let partition_bytes: i64 = client
        .query_one(
            "SELECT pg_total_relation_size('parent_low') + pg_total_relation_size('parent_high_leaf')",
            &[],
        )
        .await
        .unwrap()
        .get(0);

    let driver = server.driver(name).await;
    let schemas = driver.schemas(name).await.unwrap();
    let tables = driver.tables(name, "public").await.unwrap();

    let kinds: Vec<_> = tables.iter().map(|t| (t.name.as_str(), t.kind)).collect();
    assert_eq!(
        kinds,
        [
            ("fresh", TableKind::Table),
            ("parent", TableKind::PartitionedTable),
            ("plain", TableKind::Table),
            ("plain_copy", TableKind::MaterializedView),
            ("plain_view", TableKind::View),
            ("remote", TableKind::ForeignTable),
        ]
    );
    assert_eq!(schemas[0].table_count, 6);

    let plain = find(&tables, "plain");
    assert_eq!(plain.comment.as_deref(), Some("Ghi chú"));
    assert_eq!(plain.row_estimate, Some(1000));
    let (data, index) = (plain.data_bytes.unwrap(), plain.index_bytes.unwrap());
    assert!(data > 100_000 && index > 0);
    assert_eq!(plain.total_bytes, Some(data + index));

    let parent = find(&tables, "parent");
    assert_eq!(parent.row_estimate, Some(1000));
    assert_eq!(parent.total_bytes, Some(partition_bytes));

    let fresh = find(&tables, "fresh");
    assert_eq!((fresh.row_estimate, fresh.total_bytes), (None, Some(0)));

    assert_eq!(find(&tables, "plain_copy").row_estimate, Some(1000));
    for name in ["plain_view", "remote"] {
        let table = find(&tables, name);
        assert_eq!(table.row_estimate, None, "{name}");
        assert_eq!(table.data_bytes, None, "{name}");
        assert_eq!(table.index_bytes, None, "{name}");
        assert_eq!(table.total_bytes, None, "{name}");
    }
    server.drop_database(name).await;
}

#[tokio::test]
async fn chooses_the_default_schema() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let name = "ig_test_schemas";
    let client = server.create_database(name).await;
    let driver = server.driver(name).await;
    let list = || async {
        let schemas = driver.schemas(name).await.unwrap();
        schemas
            .into_iter()
            .map(|schema| (schema.name, schema.table_count, schema.is_default))
            .collect::<Vec<_>>()
    };

    assert_eq!(list().await, [("public".to_owned(), 0, true)]);
    assert_eq!(driver.tables(name, "public").await.unwrap(), []);

    client
        .batch_execute("DROP SCHEMA public; CREATE SCHEMA a; CREATE SCHEMA b; CREATE TABLE b.t ()")
        .await
        .unwrap();
    assert_eq!(
        list().await,
        [("a".to_owned(), 0, false), ("b".to_owned(), 1, true)]
    );
    server.drop_database(name).await;
}

#[tokio::test]
async fn reconnects_after_the_server_closes_the_session() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let name = "ig_test_lost";
    let mut client = server.create_database(name).await;
    client
        .batch_execute("CREATE TABLE locked (id int)")
        .await
        .unwrap();
    let driver = server.driver(name).await;

    let transaction = client.transaction().await.unwrap();
    transaction
        .batch_execute("LOCK TABLE locked IN ACCESS EXCLUSIVE MODE")
        .await
        .unwrap();
    let (interrupted, terminated) = tokio::join!(driver.tables(name, "public"), async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        server.terminate_sessions(name).await
    });
    transaction.rollback().await.unwrap();

    assert_eq!(terminated, 1);
    assert_eq!(interrupted.unwrap_err().code, ErrorCode::ConnectionLost);
    assert_eq!(driver.tables(name, "public").await.unwrap().len(), 1);

    assert_eq!(server.terminate_sessions(name).await, 1);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(driver.tables(name, "public").await.unwrap().len(), 1);
    server.drop_database(name).await;
}

#[tokio::test]
async fn uses_tls_only_when_the_server_offers_it() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let name = "ig_test_tls";
    server.create_database(name).await;

    server.switch_tls("off").await;
    let plain = server.driver(name).await;
    let plain_uses_tls = server.uses_tls(name).await;
    drop(plain);
    server.terminate_sessions(name).await;

    server.switch_tls("on").await;
    let encrypted = server.driver(name).await;
    let encrypted_uses_tls = server.uses_tls(name).await;
    let schemas = encrypted.schemas(name).await.unwrap();

    server.switch_tls("off").await;
    assert!(!plain_uses_tls);
    assert!(encrypted_uses_tls);
    assert_eq!(schemas.len(), 1);
    server.drop_database(name).await;
}

#[tokio::test]
async fn lists_300_tables_in_under_a_second() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let name = "ig_test_many";
    let client = server.create_database(name).await;
    client
        .batch_execute(
            "DO $$ BEGIN FOR i IN 1..300 LOOP
                EXECUTE format('CREATE TABLE table_%s (id int PRIMARY KEY, note text)', i);
            END LOOP; END $$",
        )
        .await
        .unwrap();
    let driver = server.driver(name).await;

    let started = Instant::now();
    let tables = driver.tables(name, "public").await.unwrap();
    let elapsed = started.elapsed();

    assert_eq!(tables.len(), 300);
    assert!(elapsed < Duration::from_secs(1), "{elapsed:?}");
    server.drop_database(name).await;
}

struct Recorder(AtomicUsize);

#[async_trait]
impl Dialer for Recorder {
    async fn dial(&self, host: &str, port: u16) -> Result<Stream, AppError> {
        self.0.fetch_add(1, Ordering::Relaxed);
        tokio::time::sleep(Duration::from_millis(300)).await;
        let stream = TcpStream::connect((host, port)).await;
        stream
            .map(Stream::new)
            .map_err(|_| ErrorCode::SshUnreachable.into())
    }
}

#[tokio::test]
async fn sends_everything_through_the_dialer() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let database = "ig_test_dialer";
    let client = server.create_database(database).await;
    client
        .batch_execute(
            "CREATE VIEW slow AS SELECT i FROM generate_series(1, 600) i WHERE pg_sleep(0.1) IS NOT NULL",
        )
        .await
        .unwrap();
    let dialer = Arc::new(Recorder(AtomicUsize::new(0)));
    let login = server.login(Some(database));
    let session = ig_drivers::open_through(System::Postgresql, login, Some(dialer.clone()))
        .await
        .unwrap();
    let driver = session.driver.sql().unwrap();
    let dials = || dialer.0.load(Ordering::Relaxed);

    assert_eq!(driver.schemas(database).await.unwrap().len(), 1);
    assert_eq!(dials(), 1);
    let wait = async || {
        let started = Instant::now();
        driver.wait_until_connected().await;
        started.elapsed()
    };
    assert!(wait().await < Duration::from_millis(50));

    assert_eq!(server.terminate_sessions(database).await, 1);
    let (schemas, waited) = tokio::join!(driver.schemas(database), async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        wait().await
    });
    assert_eq!(schemas.unwrap().len(), 1);
    assert!(waited > Duration::from_millis(100), "{waited:?}");
    assert_eq!(dials(), 2);

    let table = TablePath {
        database,
        schema: "public",
        table: "slow",
    };
    let counting = driver.count_rows(table, &[]);
    assert!(timeout(Duration::from_secs(1), counting).await.is_err());
    let running = "SELECT count(*) FROM pg_stat_activity
        WHERE datname = $1 AND application_name = 'adminer-instrument' AND state = 'active'";
    for _ in 0..40 {
        let row = server.admin.query_one(running, &[&database]).await.unwrap();
        if row.get::<_, i64>(0) == 0 {
            assert_eq!(dials(), 3);
            drop((driver, client));
            return server.drop_database(database).await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the abandoned query is still running");
}

#[tokio::test]
async fn asks_for_a_password_when_the_server_wants_one() {
    let Some(server) = Server::from_env().await else {
        return;
    };
    let mut login = server.login(None);
    login.password.clear();

    assert_eq!(open_error(login).await.code, ErrorCode::PasswordRequired);
}
