#![allow(dead_code)]

pub mod dump;

use std::{
    env,
    io::{self, Write},
    sync::Arc,
    time::Duration,
};

use ig_core::{AppError, SqlDriver, System};
use ig_drivers::{Login, Session};
use tokio_postgres::{Client, Config, NoTls, config::Host};

pub struct Server {
    config: Config,
    pub admin: Client,
}

impl Server {
    pub async fn from_env() -> Option<Self> {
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

    pub fn login(&self, database: Option<&str>) -> Login {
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

    pub async fn driver(&self, database: &str) -> Arc<dyn SqlDriver> {
        let session = open(self.login(Some(database))).await.unwrap();
        session.driver.sql().unwrap()
    }

    pub async fn create_database(&self, name: &str) -> Client {
        let name = quote(name);
        let drop = format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)");
        let create = format!("CREATE DATABASE {name} TEMPLATE template0");
        self.admin.batch_execute(&drop).await.unwrap();
        self.admin.batch_execute(&create).await.unwrap();
        let mut config = self.config.clone();
        config.dbname(name[1..name.len() - 1].replace("\"\"", "\""));
        connect(&config).await
    }

    pub async fn drop_database(&self, name: &str) {
        let statement = format!("DROP DATABASE {} WITH (FORCE)", quote(name));
        self.admin.batch_execute(&statement).await.unwrap();
    }

    pub async fn terminate_sessions(&self, database: &str) -> u64 {
        self.admin
            .execute(
                "SELECT pg_terminate_backend(pid, 5000) FROM pg_stat_activity
                WHERE datname = $1 AND application_name = 'adminer-instrument'",
                &[&database],
            )
            .await
            .unwrap()
    }

    pub async fn uses_tls(&self, database: &str) -> bool {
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

    pub async fn switch_tls(&self, value: &str) {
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

pub async fn connect(config: &Config) -> Client {
    let (client, connection) = config.connect(NoTls).await.unwrap();
    tokio::spawn(connection);
    client
}

pub async fn open(login: Login) -> Result<Session, AppError> {
    ig_drivers::open(System::Postgresql, login).await
}

pub async fn open_error(login: Login) -> AppError {
    open(login).await.err().unwrap()
}

pub fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}
