use std::{
    env,
    io::{self, Write},
    sync::Arc,
    time::{Duration, Instant},
};

use ig_core::{AppError, ErrorCode, SqlDriver, System, Table, TableKind};
use ig_drivers::{Login, Session};
use tokio_postgres::{Client, Config, NoTls, config::Host};

struct Server {
    config: Config,
    admin: Client,
}

impl Server {
    async fn from_env() -> Option<Self> {
        let Ok(url) = env::var("TEST_POSTGRES_URL") else {
            io::stderr()
                .write_all(b"SKIPPED: TEST_POSTGRES_URL is not set, run `make test-db`\n")
                .unwrap();
            return None;
        };
        let config: Config = url.parse().unwrap();
        let admin = connect(&config).await;
        Some(Self { config, admin })
    }

    fn login(&self, database: Option<&str>) -> Login {
        let Host::Tcp(host) = &self.config.get_hosts()[0] else {
            panic!("TEST_POSTGRES_URL must use TCP");
        };
        Login {
            server: format!("{host}:{}", self.config.get_ports()[0]),
            username: self.config.get_user().unwrap().to_owned(),
            password: String::from_utf8(self.config.get_password().unwrap().to_vec()).unwrap(),
            database: database.map(str::to_owned),
        }
    }

    async fn driver(&self, database: &str) -> Arc<dyn SqlDriver> {
        open(self.login(Some(database))).await.unwrap().driver
    }

    async fn create_database(&self, name: &str) -> Client {
        let name = quote(name);
        let drop = format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)");
        let create = format!("CREATE DATABASE {name} TEMPLATE template0");
        self.admin.batch_execute(&drop).await.unwrap();
        self.admin.batch_execute(&create).await.unwrap();
        let mut config = self.config.clone();
        config.dbname(name[1..name.len() - 1].replace("\"\"", "\""));
        connect(&config).await
    }

    async fn drop_database(&self, name: &str) {
        let statement = format!("DROP DATABASE {} WITH (FORCE)", quote(name));
        self.admin.batch_execute(&statement).await.unwrap();
    }

    async fn terminate_sessions(&self, database: &str) -> u64 {
        self.admin
            .execute(
                "SELECT pg_terminate_backend(pid, 5000) FROM pg_stat_activity
                WHERE datname = $1 AND application_name = 'adminer-instrument'",
                &[&database],
            )
            .await
            .unwrap()
    }

    async fn uses_tls(&self, database: &str) -> bool {
        self.admin
            .query_one(
                "SELECT s.ssl FROM pg_stat_ssl s JOIN pg_stat_activity a USING (pid)
                WHERE a.datname = $1 AND a.application_name = 'adminer-instrument'",
                &[&database],
            )
            .await
            .unwrap()
            .get(0)
    }

    async fn switch_tls(&self, value: &str) {
        let statement = format!("ALTER SYSTEM SET ssl = {value}");
        self.admin.batch_execute(&statement).await.unwrap();
        self.admin
            .batch_execute("SELECT pg_reload_conf()")
            .await
            .unwrap();
        for _ in 0..100 {
            let current: String = connect(&self.config)
                .await
                .query_one("SHOW ssl", &[])
                .await
                .unwrap()
                .get(0);
            if current == value {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the server did not switch ssl to {value}");
    }
}

async fn connect(config: &Config) -> Client {
    let (client, connection) = config.connect(NoTls).await.unwrap();
    tokio::spawn(connection);
    client
}

async fn open(login: Login) -> Result<Session, AppError> {
    ig_drivers::open(System::Postgresql, login).await
}

async fn open_error(login: Login) -> AppError {
    open(login).await.err().unwrap()
}

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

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
