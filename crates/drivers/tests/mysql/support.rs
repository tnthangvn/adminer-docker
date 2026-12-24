use std::{
    env,
    io::{self, Write},
    process::Stdio,
    sync::Arc,
};

use ig_core::{AppError, ErrorCode, SqlDriver, System, TablePath};
use ig_drivers::{Login, Session};
use mysql_async::{Conn, OptsBuilder, prelude::Queryable};
use tokio::{io::AsyncWriteExt, process::Command};

pub const SHOP: &str = include_str!("shop.sql");
pub const ITEM: &str = "order `item`` \"x\"";
pub const NOT_UNDONE: &str = "Some changes are saved and were not undone, because their tables have \
    no transactions (MyISAM, MEMORY and others).";

pub struct Fixture {
    pub database: String,
    pub admin: Conn,
    pub driver: Arc<dyn SqlDriver>,
}

impl Fixture {
    pub async fn new(database: &str, setup: &str) -> Option<Self> {
        let mut admin = admin().await?;
        let name = quote(database);
        let create = format!(
            "DROP DATABASE IF EXISTS {name}; CREATE DATABASE {name} CHARACTER SET utf8mb4; USE {name}"
        );
        admin.query_drop(create).await.unwrap();
        if !setup.is_empty() {
            admin.query_drop(setup).await.unwrap();
        }
        let session = open(login(Some(database))).await.unwrap();
        Some(Self {
            database: database.to_owned(),
            admin,
            driver: session.driver.sql().unwrap(),
        })
    }

    pub fn table<'a>(&'a self, table: &'a str) -> TablePath<'a> {
        TablePath {
            database: &self.database,
            schema: "-",
            table,
        }
    }

    pub async fn open_as(&mut self, user: &str, grants: &[&str]) -> Self {
        self.run(&format!(
            "DROP USER IF EXISTS {user}; CREATE USER {user} IDENTIFIED BY 'r'"
        ))
        .await;
        for grant in grants {
            self.run(&format!("GRANT {grant} TO {user}")).await;
        }
        let session = open(Login {
            username: user.to_owned(),
            password: "r".to_owned(),
            ..login(Some(&self.database))
        });
        Self {
            database: self.database.clone(),
            admin: admin().await.unwrap(),
            driver: session.await.unwrap().driver.sql().unwrap(),
        }
    }

    pub async fn run(&mut self, statement: &str) {
        self.admin.query_drop(statement).await.unwrap();
    }

    pub async fn single(&mut self, query: &str) -> String {
        single(&mut self.admin, query).await
    }

    pub async fn drop(mut self) {
        let statement = format!("DROP DATABASE {}", quote(&self.database));
        self.run(&statement).await;
    }
}

pub async fn single(admin: &mut Conn, query: &str) -> String {
    let query = format!("SELECT CAST(({query}) AS CHAR)");
    let value: Option<Option<String>> = admin.query_first(query).await.unwrap();
    value.flatten().unwrap_or_else(|| "NULL".to_owned())
}

pub async fn admin() -> Option<Conn> {
    let Ok(address) = env::var("TEST_MYSQL_ADDRESS") else {
        io::stderr()
            .write_all(b"SKIPPED: TEST_MYSQL_ADDRESS is not set, run `make test-db`\n")
            .unwrap();
        return None;
    };
    let (host, port) = address.split_once(':').unwrap();
    let options = OptsBuilder::default()
        .ip_or_hostname(host)
        .tcp_port(port.parse().unwrap())
        .prefer_socket(false)
        .user(Some("root"))
        .pass(env::var("TEST_MYSQL_PASSWORD").ok())
        .setup(vec![
            "SET NAMES utf8mb4, sql_mode = 'STRICT_ALL_TABLES', cte_max_recursion_depth = 5000",
        ]);
    let options = if is_mariadb() {
        options.setup(vec![
            "SET NAMES utf8mb4, sql_mode = 'STRICT_ALL_TABLES', max_recursive_iterations = 5000",
        ])
    } else {
        options
    };
    Some(Conn::new(options).await.unwrap())
}

pub fn login(database: Option<&str>) -> Login {
    Login {
        server: env::var("TEST_MYSQL_ADDRESS").unwrap(),
        username: "root".to_owned(),
        password: env::var("TEST_MYSQL_PASSWORD").unwrap(),
        database: database.map(str::to_owned),
    }
}

pub fn is_mariadb() -> bool {
    env::var("TEST_MYSQL_CLIENT").is_ok_and(|client| client == "mariadb")
}

pub fn has_tls() -> bool {
    env::var("TEST_MYSQL_TLS").unwrap() == "on"
}

pub async fn open(login: Login) -> Result<Session, AppError> {
    ig_drivers::open(System::Mysql, login).await
}

pub async fn open_error(login: Login) -> AppError {
    open(login).await.err().unwrap()
}

pub async fn sessions(admin: &mut Conn, database: &str) -> Vec<u64> {
    let query = "SELECT ID FROM information_schema.PROCESSLIST
        WHERE DB = ? AND ID <> CONNECTION_ID() AND USER = 'root' ORDER BY ID";
    admin.exec(query, (database,)).await.unwrap()
}

pub fn quote(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

pub fn message(error: AppError) -> String {
    assert_eq!(error.code, ErrorCode::QueryFailed, "{error:?}");
    error.message.unwrap()
}

pub async fn run_with_client(database: &str, script: &str) {
    let options = [
        "--comments",
        "--default-character-set=utf8mb4",
        "--init-command=SET sql_mode = ''",
        database,
    ];
    in_container("", &options, script).await;
}

pub async fn dump(database: &str) -> String {
    let options = [
        "--routines",
        "--events",
        "--hex-blob",
        "--skip-comments",
        "--skip-extended-insert",
        "--default-character-set=utf8mb4",
        database,
    ];
    let locks: &[_] = if is_mariadb() {
        &["--skip-add-locks"]
    } else {
        &[]
    };
    let dump = in_container("dump", &[locks, &options].concat(), "").await;
    let lines = dump.lines().map(|line| {
        let mut line = line.to_owned();
        while let Some(start) = line.find("DEFINER=`").or(line.find("DEFINER=\"")) {
            let end = start + line[start..].find([' ', '*']).unwrap();
            line.replace_range(start..end, "");
        }
        let line = line.replace(&format!("nextval(`{database}`."), "nextval(");
        let line = line.replace("; */;;", " */;;").replace("; ;;", " ;;");
        line.split_whitespace().collect::<Vec<_>>().join(" ")
    });
    lines.collect::<Vec<_>>().join("\n")
}

async fn in_container(suffix: &str, options: &[&str], input: &str) -> String {
    let client = env::var("TEST_MYSQL_CLIENT").unwrap();
    let program = match (suffix, is_mariadb()) {
        ("", _) => client,
        (_, true) => format!("{client}-{suffix}"),
        (_, false) => format!("{client}{suffix}"),
    };
    let mut child = Command::new("docker")
        .args(["exec", "--interactive", "--env", "MYSQL_PWD"])
        .arg(env::var("TEST_MYSQL_CONTAINER").unwrap())
        .args([&program, "--user=root"])
        .args(is_mariadb().then_some("--skip-ssl"))
        .args(options)
        .env("MYSQL_PWD", env::var("TEST_MYSQL_PASSWORD").unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let content = input.to_owned();
    let writing = tokio::spawn(async move { stdin.write_all(content.as_bytes()).await });
    let output = child.wait_with_output().await.unwrap();
    let _ = writing.await.unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}\n{input}");
    String::from_utf8(output.stdout).unwrap()
}
