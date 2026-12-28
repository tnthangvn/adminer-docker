#![cfg(unix)]

mod support;

use std::{
    env, fs,
    io::{self, Write},
    path::PathBuf,
    process::Command,
    time::Duration,
};

use axum::Router;
use serde_json::{Value, json};
use support::{Machine, call, error_body, json_body};

struct Lab {
    machine: Machine,
    router: Router,
    keys: PathBuf,
    port: u16,
}

impl Lab {
    fn new() -> Option<Self> {
        let Some(keys) = env::var_os("TEST_SSH_DIR").map(PathBuf::from) else {
            io::stderr()
                .write_all(b"SKIPPED: TEST_SSH_DIR is not set, run `make test-db`\n")
                .unwrap();
            return None;
        };
        let port = variable("TEST_SSH_PORT").parse().unwrap();
        let machine = Machine::new();
        let config = format!(
            "Host bastion\n  HostName 127.0.0.1\n  Port {port}\n  User app\n  IdentityFile {}\n\
             Host inner\n  User app\n  ProxyJump bastion\n\
             Host via-*\n  ProxyCommand false %h\n",
            keys.join("ed25519").display()
        );
        fs::write(machine.path(".ssh/config"), config).unwrap();
        Some(Self {
            router: machine.start(),
            machine,
            keys,
            port,
        })
    }

    fn restart(&mut self) {
        self.router = self.machine.start();
    }

    fn direct(&self, user: &str, sign_in: Value) -> Value {
        json!({ "host": "127.0.0.1", "user": user, "port": self.port, "signIn": sign_in })
    }

    fn key(&self, name: &str) -> Value {
        json!({ "method": "key", "path": self.keys.join(name) })
    }

    async fn send(&self, method: &str, path: &str, body: &Value) -> (u16, Value) {
        let (status, answer) = call(&self.router, method, path, &body.to_string()).await;
        for secret in [
            "TEST_SSH_PASSWORD",
            "TEST_SSH_PASSPHRASE",
            "POSTGRES_PASSWORD",
            "REDIS_PASSWORD",
        ] {
            assert!(!answer.contains(&variable(secret)));
        }
        let answer = if answer.is_empty() {
            Value::Null
        } else {
            json_body(&answer)
        };
        (status, answer)
    }

    async fn post_trusting(&self, path: &str, body: &Value) -> (u16, Value) {
        loop {
            let (status, answer) = self.send("POST", path, body).await;
            if answer["error"]["code"] != "SSH.HOST_UNKNOWN" {
                return (status, answer);
            }
            let key = &answer["error"]["hostKey"];
            let (status, answer) = self.send("POST", "/api/ssh/known-hosts", key).await;
            assert_eq!(status, 204, "{answer}");
        }
    }

    async fn open(&self, ssh: Value) -> (u16, Value) {
        self.post_trusting("/api/connections", &connection(ssh))
            .await
    }

    async fn save(&self, connection: Value) -> String {
        let profile = json!({ "name": "Shop", "savePasswords": true, "connection": connection });
        let (status, profile) = self.send("POST", "/api/profiles", &profile).await;
        assert_eq!(status, 201, "{profile}");
        let id = profile["id"].as_str().unwrap().to_owned();
        let connect = format!("/api/profiles/{id}/connect");
        let (status, answer) = self.post_trusting(&connect, &json!({})).await;
        assert_eq!(status, 201, "{answer}");
        id
    }

    async fn databases(&self, id: &str) -> (u16, Value) {
        let path = format!("/api/connections/{id}/databases");
        self.send("GET", &path, &Value::Null).await
    }
}

fn variable(name: &str) -> String {
    env::var(name).unwrap()
}

fn connection(ssh: Value) -> Value {
    json!({
        "system": "postgresql",
        "server": "db",
        "username": "postgres",
        "password": variable("POSTGRES_PASSWORD"),
        "ssh": ssh,
    })
}

fn redis(ssh: Value) -> Value {
    json!({
        "system": "redis",
        "server": "cache",
        "username": "",
        "password": variable("REDIS_PASSWORD"),
        "ssh": ssh,
    })
}

fn password() -> Value {
    json!({ "method": "password", "password": variable("TEST_SSH_PASSWORD") })
}

fn in_bastion(command: &str) -> String {
    let output = Command::new("docker")
        .args(["exec", &variable("TEST_SSH_CONTAINER"), "sh", "-c", command])
        .output()
        .unwrap();
    String::from_utf8(output.stdout).unwrap()
}

fn sessions_of_cut() -> String {
    in_bastion("ps -o args | grep -c '[s]shd.*: cut'")
        .trim()
        .to_owned()
}

fn only_postgres() -> Value {
    json!([{ "name": "postgres", "isProtected": true }])
}

#[tokio::test]
async fn connects_with_each_way_to_sign_in() {
    let Some(lab) = Lab::new() else { return };
    let mut locked = lab.key("locked");
    locked["passphrase"] = variable("TEST_SSH_PASSPHRASE").into();
    let config = json!({ "method": "config" });

    for (ssh, via) in [
        (lab.direct("app", password()), "127.0.0.1"),
        (lab.direct("app", lab.key("ed25519")), "127.0.0.1"),
        (lab.direct("app", locked), "127.0.0.1"),
        (json!({ "host": "bastion", "signIn": config }), "bastion"),
        (json!({ "host": "inner", "signIn": password() }), "inner"),
    ] {
        let (status, connection) = lab.open(ssh.clone()).await;
        assert_eq!(status, 201, "{ssh} {connection}");
        assert_eq!(connection["via"], via);
        assert_eq!(connection["server"], "db:5432");
        let id = connection["id"].as_str().unwrap();
        assert_eq!(lab.databases(id).await, (200, only_postgres()));
    }
}

#[tokio::test]
async fn tells_what_went_wrong_on_the_way() {
    let Some(lab) = Lab::new() else { return };
    let wrong = json!({ "method": "password", "password": "wrong" });
    let mut nowhere = lab.direct("app", password());
    nowhere["port"] = 1.into();
    let wrong_key = |name| {
        let mut key = lab.key(name);
        key["passphrase"] = "wrong".into();
        key
    };
    let mut empty = lab.key("locked");
    empty["passphrase"] = "".into();
    let via = |host| json!({ "host": host, "signIn": password() });

    for (ssh, status, code) in [
        (lab.direct("app", wrong), 422, "SSH.LOGIN_FAILED"),
        (
            lab.direct("app", lab.key("stranger")),
            422,
            "SSH.LOGIN_FAILED",
        ),
        (
            lab.direct("app", lab.key("locked")),
            422,
            "SSH.PASSPHRASE_REQUIRED",
        ),
        (lab.direct("app", empty), 422, "SSH.PASSPHRASE_REQUIRED"),
        (
            lab.direct("app", wrong_key("locked")),
            422,
            "SSH.PASSPHRASE_WRONG",
        ),
        (
            lab.direct("app", wrong_key("locked-pem")),
            422,
            "SSH.PASSPHRASE_WRONG",
        ),
        (
            lab.direct("app", lab.key("missing")),
            422,
            "SSH.KEY_UNREADABLE",
        ),
        (nowhere, 502, "SSH.UNREACHABLE"),
        (via("via-gate"), 502, "SSH.UNREACHABLE"),
        (via("via-$(id)"), 400, "REQUEST.INVALID"),
    ] {
        assert_eq!(lab.open(ssh).await, (status, error_body(code)));
    }

    let mut elsewhere = connection(lab.direct("app", password()));
    elsewhere["server"] = "db:1".into();
    let answer = lab.post_trusting("/api/connections", &elsewhere).await;
    assert_eq!(answer, (502, error_body("CONNECTION.UNREACHABLE")));
}

#[tokio::test]
async fn asks_about_an_unknown_host_and_refuses_a_changed_one() {
    let Some(mut lab) = Lab::new() else { return };
    let request = connection(lab.direct("app", password()));

    let (status, answer) = lab.send("POST", "/api/connections", &request).await;
    assert_eq!(status, 409);
    let error = &answer["error"];
    assert_eq!(error["code"], "SSH.HOST_UNKNOWN");
    let key = &error["hostKey"];
    assert_eq!(key["host"], "127.0.0.1");
    assert_eq!(key["port"], lab.port);
    assert_eq!(key["algorithm"], "ssh-ed25519");
    let fingerprint = in_bastion("ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub");
    assert!(fingerprint.contains(key["fingerprint"].as_str().unwrap()));
    assert!(!lab.machine.path(".ssh/known_hosts").exists());

    let id = lab.save(connection(lab.direct("app", password()))).await;
    let stranger = fs::read_to_string(lab.keys.join("stranger.pub")).unwrap();
    let record = format!("[127.0.0.1]:{} {stranger}", lab.port);
    fs::write(lab.machine.path(".ssh/known_hosts"), record).unwrap();
    lab.restart();
    let (status, answer) = lab.databases(&id).await;
    assert_eq!(status, 409);
    assert_eq!(answer["error"]["code"], "SSH.HOST_CHANGED");
    assert_eq!(&answer["error"]["hostKey"], key);
}

#[tokio::test]
async fn reopens_the_tunnel_after_a_cut_and_after_a_restart() {
    let Some(mut lab) = Lab::new() else { return };
    let id = lab.save(connection(lab.direct("cut", password()))).await;
    assert_eq!(lab.databases(&id).await, (200, only_postgres()));

    for _ in 0..5 {
        in_bastion("pkill -f 'sshd.*: cut'");
        let (first, second, third) =
            tokio::join!(lab.databases(&id), lab.databases(&id), lab.databases(&id));
        for answer in [first, second, third] {
            assert_eq!(answer, (200, only_postgres()));
        }
    }

    lab.restart();
    assert_eq!(lab.databases(&id).await, (200, only_postgres()));

    let path = format!("/api/connections/{id}");
    assert_eq!(lab.send("DELETE", &path, &Value::Null).await.0, 204);
    for _ in 0..50 {
        if sessions_of_cut() == "0" {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the tunnel is still open after closing the connection");
}

#[tokio::test]
async fn asks_again_for_a_passphrase_that_was_not_saved() {
    let Some(mut lab) = Lab::new() else { return };
    let mut locked = lab.key("locked");
    locked["passphrase"] = variable("TEST_SSH_PASSPHRASE").into();
    let id = lab.save(connection(lab.direct("app", locked))).await;
    let mut change = json!({
        "name": "Shop",
        "savePasswords": true,
        "connection": connection(lab.direct("app", lab.key("locked"))),
    });
    change["connection"]["ssh"]["signIn"]["passphrase"] = "".into();
    let path = format!("/api/profiles/{id}");
    let (_, profile) = lab.send("PUT", &path, &change).await;
    assert_eq!(profile["hasSshSecret"], false);
    assert_eq!(profile["isOpen"], true);
    lab.restart();

    let lost = lab.databases(&id).await;
    assert_eq!(lost, (409, error_body("CONNECTION.PASSWORD_NEEDED")));
    change["connection"]["ssh"]["signIn"]["passphrase"] = "wrong".into();
    assert_eq!(lab.send("PUT", &path, &change).await.0, 200);
    let lost = lab.databases(&id).await;
    assert_eq!(lost, (409, error_body("CONNECTION.PASSWORD_NEEDED")));
    let secret = json!({ "sshSecret": variable("TEST_SSH_PASSPHRASE") });
    let (status, _) = lab.send("POST", &format!("{path}/connect"), &secret).await;
    assert_eq!(status, 201);
    assert_eq!(lab.databases(&id).await, (200, only_postgres()));
}

#[tokio::test]
async fn reaches_redis_and_reopens_it() {
    let Some(mut lab) = Lab::new() else { return };
    let mut locked_out = redis(lab.direct("app", password()));
    locked_out["password"] = "".into();
    let answer = lab.post_trusting("/api/connections", &locked_out).await;
    assert_eq!(answer, (422, error_body("PROFILE.PASSWORD_REQUIRED")));

    let id = lab.save(redis(lab.direct("snip", password()))).await;
    let connection = format!("/api/connections/{id}");
    let (_, opened) = lab.send("GET", &connection, &Value::Null).await;
    assert_eq!(opened["server"], "cache:6379");
    assert_eq!(opened["via"], "127.0.0.1");

    let command = format!("{connection}/redis/0/command");
    let ping = json!({ "command": "SET visits 1" });
    let read = json!({
        "key": { "text": "visits", "encoding": "utf8" },
        "cursor": null,
        "limit": 10,
        "textLimit": 100,
    });
    let get = format!("{connection}/redis/0/keys/get");
    let (status, answer) = lab.send("POST", &command, &ping).await;
    assert_eq!((status, &answer["reply"]), (200, &json!("OK")));
    for _ in 0..5 {
        in_bastion("pkill -f 'sshd.*: snip'");
        let (first, second, third) = tokio::join!(
            lab.send("POST", &get, &read),
            lab.send("POST", &command, &ping),
            lab.send("POST", &get, &read)
        );
        for (status, answer) in [first, second, third] {
            assert_eq!(status, 200, "{answer}");
        }
    }

    lab.restart();
    let (status, answer) = lab.send("POST", &get, &read).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["entries"][0]["value"]["text"], "1");
}
