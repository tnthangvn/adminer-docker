mod support;

use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::Router;
use serde_json::{Value, json};
use support::{Machine, call, error_body, json_body};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::JoinSet,
};

const PASSWORD: &str = "database-pass";
const PASSPHRASE: &str = "key-pass";

fn input() -> Value {
    json!({
        "name": " Sales ",
        "savePasswords": true,
        "connection": {
            "system": "postgresql",
            "server": "db.internal",
            "username": "reporter",
            "password": PASSWORD,
            "database": "",
            "ssh": {
                "host": "bastion",
                "user": "deploy",
                "port": 2222,
                "signIn": { "method": "key", "path": "id_ed25519", "passphrase": PASSPHRASE },
            },
        },
    })
}

fn direct(server: &str) -> Value {
    json!({
        "name": "Local",
        "savePasswords": true,
        "connection": { "system": "postgresql", "server": server, "username": "app" },
    })
}

async fn send(router: &Router, method: &str, path: &str, body: &Value) -> (u16, Value) {
    let (status, answer) = call(router, method, path, &body.to_string()).await;
    for secret in [PASSWORD, PASSPHRASE] {
        assert!(path.ends_with("/reveal") || !answer.contains(secret));
    }
    let answer = if answer.is_empty() {
        Value::Null
    } else {
        json_body(&answer)
    };
    (status, answer)
}

async fn create(router: &Router, input: &Value) -> String {
    let (status, profile) = send(router, "POST", "/api/profiles", input).await;
    assert_eq!(status, 201, "{profile}");
    profile["id"].as_str().unwrap().to_owned()
}

async fn reveal(router: &Router, id: &str, field: &str) -> Value {
    let path = format!("/api/profiles/{id}/reveal");
    let (status, answer) = send(router, "POST", &path, &json!({ "field": field })).await;
    assert_eq!(status, 200);
    answer
}

#[tokio::test]
async fn saves_lists_reveals_and_deletes_a_profile() {
    let router = Machine::new().start();

    let (status, profile) = send(&router, "POST", "/api/profiles", &input()).await;
    let id = profile["id"].as_str().unwrap();
    let expected = json!({
        "id": id,
        "name": "Sales",
        "system": "postgresql",
        "server": "db.internal",
        "username": "reporter",
        "database": null,
        "ssh": {
            "host": "bastion",
            "user": "deploy",
            "port": 2222,
            "method": "key",
            "path": "id_ed25519",
        },
        "savesPasswords": true,
        "hasPassword": true,
        "hasSshSecret": true,
        "isOpen": false,
    });
    assert_eq!((status, &profile), (201, &expected));
    let listed = send(&router, "GET", "/api/profiles", &Value::Null).await;
    assert_eq!(listed, (200, json!([expected])));

    let password = reveal(&router, id, "password").await;
    assert_eq!(password, json!({ "value": PASSWORD }));
    let passphrase = reveal(&router, id, "sshSecret").await;
    assert_eq!(passphrase, json!({ "value": PASSPHRASE }));

    let path = format!("/api/profiles/{id}");
    let deleted = send(&router, "DELETE", &path, &Value::Null).await;
    assert_eq!(deleted, (204, Value::Null));
    let listed = send(&router, "GET", "/api/profiles", &Value::Null).await;
    assert_eq!(listed, (200, json!([])));
}

#[tokio::test]
async fn keeps_replaces_and_forgets_passwords() {
    let router = Machine::new().start();
    let id = create(&router, &input()).await;
    let path = format!("/api/profiles/{id}");

    let mut change = input();
    change["connection"]
        .as_object_mut()
        .unwrap()
        .remove("password");
    change["connection"]["ssh"]["signIn"] = json!({ "method": "key", "path": "id_ed25519" });
    let (status, profile) = send(&router, "PUT", &path, &change).await;
    assert_eq!((status, &profile["hasPassword"]), (200, &json!(true)));
    let password = reveal(&router, &id, "password").await;
    assert_eq!(password["value"], PASSWORD);
    let passphrase = reveal(&router, &id, "sshSecret").await;
    assert_eq!(passphrase["value"], PASSPHRASE);

    change["connection"]["password"] = "".into();
    let (_, profile) = send(&router, "PUT", &path, &change).await;
    assert_eq!(profile["hasPassword"], false);
    assert_eq!(profile["hasSshSecret"], true);
    assert_eq!(reveal(&router, &id, "password").await["value"], "");

    let mut forget = input();
    forget["savePasswords"] = false.into();
    let (_, profile) = send(&router, "PUT", &path, &forget).await;
    assert_eq!(profile["savesPasswords"], false);
    assert_eq!(profile["hasPassword"], false);
    assert_eq!(profile["hasSshSecret"], false);
}

#[tokio::test]
async fn refuses_invalid_profiles_without_repeating_them() {
    let router = Machine::new().start();
    let mut inputs = vec![json!({}), json!([PASSWORD])];
    for (pointer, value) in [
        ("/name", json!("  ")),
        ("/savePasswords", json!(PASSWORD)),
        ("/connection/password", json!([PASSWORD])),
        ("/connection/system", json!("oracle")),
        ("/connection/ssh/host", json!(" ")),
        ("/connection/ssh/port", json!(0)),
        ("/connection/ssh/port", json!(65536)),
        ("/connection/ssh/signIn/path", json!("")),
        ("/connection/ssh/signIn/method", json!("agent")),
    ] {
        let mut input = input();
        *input.pointer_mut(pointer).unwrap() = value;
        inputs.push(input);
    }

    for input in inputs {
        let answer = send(&router, "POST", "/api/profiles", &input).await;
        assert_eq!(answer, (400, error_body("REQUEST.INVALID")), "{input}");
    }
}

#[tokio::test]
async fn reports_unknown_profiles() {
    let router = Machine::new().start();
    let requests = [
        ("PUT", "", input()),
        ("DELETE", "", Value::Null),
        ("POST", "/reveal", json!({ "field": "password" })),
        ("POST", "/connect", json!({})),
    ];

    for (method, action, body) in requests {
        let path = format!("/api/profiles/unknown{action}");
        let answer = send(&router, method, &path, &body).await;
        assert_eq!(answer, (404, error_body("PROFILE.NOT_FOUND")), "{path}");
    }
}

#[tokio::test]
async fn an_unreadable_store_can_only_be_set_aside() {
    let machine = Machine::new();
    let router = machine.start();
    let id = create(&router, &input()).await;
    let reset = || send(&router, "POST", "/api/profiles/reset", &Value::Null);
    assert_eq!(reset().await, (409, error_body("STORE.READABLE")));

    let sealed = fs::read(machine.path("config/profiles.enc")).unwrap();
    fs::remove_file(machine.path("config/master.key")).unwrap();
    for path in ["/api/profiles", &format!("/api/connections/{id}")] {
        let answer = send(&router, "GET", path, &Value::Null).await;
        assert_eq!(answer, (500, error_body("STORE.UNREADABLE")));
    }

    assert_eq!(reset().await, (204, Value::Null));
    let listed = send(&router, "GET", "/api/profiles", &Value::Null).await;
    assert_eq!(listed, (200, json!([])));
    let kept = fs::read_dir(machine.path("config"))
        .unwrap()
        .map(|entry| fs::read(entry.unwrap().path()).unwrap())
        .any(|content| content == sealed);
    assert!(kept);
}

async fn password_only_server() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let logins = Arc::new(AtomicUsize::new(0));
    let counted = logins.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            counted.fetch_add(1, Ordering::Relaxed);
            tokio::spawn(async move {
                let mut request = [0; 1024];
                let _ = socket.read(&mut request).await;
                tokio::time::sleep(Duration::from_millis(300)).await;
                let _ = socket.write_all(b"N").await;
                let _ = socket.read(&mut request).await;
                let _ = socket.write_all(b"R\0\0\0\x08\0\0\0\x03").await;
                let _ = socket.read(&mut request).await;
            });
        }
    });
    (address, logins)
}

#[tokio::test]
async fn requests_arriving_together_reopen_the_connection_once() {
    let router = Machine::new().start();
    let (address, logins) = password_only_server().await;
    let id = create(&router, &direct(&address)).await;

    let mut requests = JoinSet::new();
    for path in ["", "/databases", "/databases/app/schemas"].repeat(4) {
        let (router, path) = (router.clone(), format!("/api/connections/{id}{path}"));
        requests.spawn(async move { send(&router, "GET", &path, &Value::Null).await });
    }
    for answer in requests.join_all().await {
        assert_eq!(answer, (409, error_body("CONNECTION.PASSWORD_NEEDED")));
    }

    assert_eq!(logins.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn asks_for_the_password_the_server_wants() {
    let router = Machine::new().start();
    let (address, _) = password_only_server().await;
    let id = create(&router, &direct(&address)).await;

    let path = format!("/api/profiles/{id}/connect");
    let answer = send(&router, "POST", &path, &json!({})).await;

    assert_eq!(answer, (422, error_body("PROFILE.PASSWORD_REQUIRED")));
}

#[tokio::test]
async fn asks_for_a_missing_ssh_password() {
    let router = Machine::new().start();
    let mut input = direct("db");
    input["connection"]["ssh"] = json!({ "host": "h", "signIn": { "method": "password" } });
    let id = create(&router, &input).await;

    let path = format!("/api/profiles/{id}/connect");
    let answer = send(&router, "POST", &path, &json!({})).await;
    assert_eq!(answer, (422, error_body("PROFILE.PASSWORD_REQUIRED")));
    let path = format!("/api/connections/{id}/databases");
    let answer = send(&router, "GET", &path, &Value::Null).await;
    assert_eq!(answer, (409, error_body("CONNECTION.PASSWORD_NEEDED")));
    let answer = send(&router, "POST", "/api/connections", &input["connection"]).await;
    assert_eq!(answer, (422, error_body("SSH.LOGIN_FAILED")));
}

#[tokio::test]
async fn lists_ssh_hosts_and_refuses_to_trust_a_key_nobody_offered() {
    let machine = Machine::new();
    fs::write(
        machine.path(".ssh/config"),
        "Host staging\n  HostName 10.0.0.5\n  User deploy\n  Port 2222\n",
    )
    .unwrap();
    let router = machine.start();

    let (status, hosts) = send(&router, "GET", "/api/ssh/hosts", &Value::Null).await;
    let expected =
        json!([{ "alias": "staging", "user": "deploy", "port": 2222, "hostname": "10.0.0.5" }]);
    assert_eq!((status, hosts), (200, expected));

    let key = json!({ "host": "10.0.0.5", "port": 2222, "fingerprint": "SHA256:any" });
    let answer = send(&router, "POST", "/api/ssh/known-hosts", &key).await;
    assert_eq!(answer, (409, error_body("SSH.HOST_NOT_OFFERED")));
    assert!(!machine.path(".ssh/known_hosts").exists());
}
