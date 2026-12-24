mod support;

#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::{
    fs,
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{
    Router,
    body::Body,
    extract::ConnectInfo,
    http::{Method, Request, Response},
};
use ig_server::{AccessPassword, LaunchCode, NetworkAccess};
use serde_json::{Value, json};
use support::{Machine, TOKEN, assert_error, call, error_body, json_body, text};
use tower::ServiceExt;

const CODE: &str = "one-time-code";
const LAN: &str = "192.168.1.5:7432";
const PHONE: &str = "192.168.1.20";
const LOOPBACK: &str = "127.0.0.1";
const LOCAL: &str = "127.0.0.1:7432";
const PROXIED: &str = "db.example.com";
const PASSWORD_API: &str = "/api/session/password";
const HEALTH: &str = "/api/health";

fn new_password() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    format!("test-{:024}", now.as_nanos())
}

struct App {
    router: Router,
    password: String,
}

struct Call<'a> {
    method: Method,
    path: &'a str,
    peer: &'a str,
    host: &'a str,
    origin: Option<&'a str>,
    token: Option<&'a str>,
    body: String,
}

impl Call<'_> {
    fn get<'a>(peer: &'a str, host: &'a str, token: Option<&'a str>) -> Call<'a> {
        Call {
            method: Method::GET,
            path: HEALTH,
            peer,
            host,
            origin: None,
            token,
            body: String::new(),
        }
    }
}

impl App {
    fn listening_on(address: &str) -> Self {
        Self::on_machine(&Machine::new(), address, Vec::new())
    }

    fn on_machine(machine: &Machine, address: &str, sqlite_folders: Vec<PathBuf>) -> Self {
        let password = new_password();
        let network = NetworkAccess::new(
            address.parse().unwrap(),
            vec![PROXIED.to_owned()],
            AccessPassword::new(&password).unwrap(),
        )
        .with_sqlite_folders(sqlite_folders);
        let code = LaunchCode::new(CODE.to_owned());
        Self {
            router: machine.start_on(Some(network), Some(code)),
            password,
        }
    }

    fn new() -> Self {
        Self::listening_on("0.0.0.0")
    }

    async fn call(&self, call: Call<'_>) -> Response<Body> {
        let mut request = Request::builder()
            .method(call.method)
            .uri(call.path)
            .header("host", call.host)
            .header("content-type", "application/json");
        if let Some(origin) = call.origin {
            request = request.header("origin", origin);
        }
        if let Some(token) = call.token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let mut request = request.body(Body::from(call.body)).unwrap();
        let peer: IpAddr = call.peer.parse().unwrap();
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(peer, 50000)));
        self.router.clone().oneshot(request).await.unwrap()
    }

    async fn enter(&self, peer: &str, password: &str) -> Response<Body> {
        self.call(Call {
            method: Method::POST,
            path: PASSWORD_API,
            peer,
            host: LAN,
            origin: Some("http://192.168.1.5:7432"),
            token: None,
            body: json!({ "password": password }).to_string(),
        })
        .await
    }

    async fn log_in(&self) -> String {
        let answer = self.enter(PHONE, &self.password).await;
        assert_eq!(answer.status(), 200);
        assert_eq!(answer.headers()["cache-control"], "no-store");
        assert!(!answer.headers().contains_key("set-cookie"));
        let body = json_body(&text(answer).await);
        body["token"].as_str().unwrap().to_owned()
    }

    async fn status(&self, peer: &str, host: &str, token: &str) -> u16 {
        let answer = self.call(Call::get(peer, host, Some(token))).await;
        answer.status().as_u16()
    }
}

#[test]
fn a_short_password_is_refused() {
    for password in ["", "           ", "12345678901", "  1234567890  "] {
        assert!(AccessPassword::new(password).is_err(), "{password:?}");
    }
    assert!(AccessPassword::new("mật khẩu dài").is_ok());
}

#[tokio::test]
async fn the_password_opens_a_session_of_its_own() {
    let app = App::new();

    let (first, second) = (app.log_in().await, app.log_in().await);

    assert_ne!(first, second);
    assert_ne!(first, TOKEN);
    assert_eq!(app.status(PHONE, LAN, &first).await, 200);
    assert_eq!(app.status(PHONE, LAN, &second).await, 200);
}

#[tokio::test]
async fn without_a_session_only_the_page_opens() {
    let app = App::new();

    for token in [None, Some(""), Some("wrong"), Some(app.password.as_str())] {
        let answer = app.call(Call::get(PHONE, LAN, token)).await;
        assert_error(answer, 401, "AUTH.PASSWORD_REQUIRED").await;
    }
    let page = Call {
        path: "/",
        ..Call::get(PHONE, LAN, None)
    };
    assert_eq!(app.call(page).await.status(), 200);
}

#[tokio::test]
async fn a_wrong_password_waits_after_five_tries() {
    let app = App::new();

    for _ in 0..5 {
        let answer = app.enter(PHONE, "wrong password").await;
        assert_error(answer, 401, "AUTH.PASSWORD_WRONG").await;
    }

    let answer = app.enter(PHONE, &app.password).await;
    assert_eq!(answer.headers()["retry-after"], "30");
    assert_error(answer, 429, "AUTH.TOO_MANY_ATTEMPTS").await;
    assert_eq!(app.enter("192.168.1.21", &app.password).await.status(), 200);
}

#[tokio::test]
async fn forwarded_headers_do_not_reset_the_wait() {
    let app = App::new();
    for _ in 0..5 {
        app.enter(PHONE, "wrong password").await;
    }

    let body = json!({ "password": app.password }).to_string();
    let mut request = Request::post(PASSWORD_API)
        .header("host", LAN)
        .header("content-type", "application/json")
        .header("x-forwarded-for", LOOPBACK)
        .header("forwarded", "for=127.0.0.1")
        .body(Body::from(body))
        .unwrap();
    let peer = SocketAddr::new(PHONE.parse().unwrap(), 50000);
    request.extensions_mut().insert(ConnectInfo(peer));

    let answer = app.router.clone().oneshot(request).await.unwrap();
    assert_eq!(answer.status(), 429);
}

#[tokio::test(start_paused = true)]
async fn a_session_ends_after_twelve_idle_hours() {
    const HOUR: Duration = Duration::from_secs(60 * 60);
    let app = App::new();
    let token = app.log_in().await;

    for _ in 0..3 {
        tokio::time::advance(HOUR * 11).await;
        assert_eq!(app.status(PHONE, LAN, &token).await, 200);
    }

    tokio::time::advance(HOUR * 12).await;
    assert_eq!(app.status(PHONE, LAN, &token).await, 401);
    assert_eq!(app.status(PHONE, LAN, &token).await, 401);
}

#[tokio::test]
async fn logging_out_ends_only_that_session() {
    let app = App::new();
    let (mine, other) = (app.log_in().await, app.log_in().await);

    for _ in 0..2 {
        let log_out = Call {
            method: Method::DELETE,
            path: PASSWORD_API,
            ..Call::get(PHONE, LAN, Some(&mine))
        };
        assert_eq!(app.call(log_out).await.status(), 204);
    }

    assert_eq!(app.status(PHONE, LAN, &mine).await, 401);
    assert_eq!(app.status(PHONE, LAN, &other).await, 200);
}

#[tokio::test]
async fn the_link_works_on_this_machine_only() {
    let app = App::new();

    assert_eq!(app.status(LOOPBACK, LOCAL, TOKEN).await, 200);
    assert_eq!(app.status(LOOPBACK, "localhost:7432", TOKEN).await, 200);
    assert_eq!(app.status("::1", "[::1]:7432", TOKEN).await, 200);
    assert_eq!(app.status("::ffff:127.0.0.1", LOCAL, TOKEN).await, 200);
    for (peer, host) in [
        (PHONE, LAN),
        (PHONE, LOCAL),
        (LOOPBACK, LAN),
        (LOOPBACK, PROXIED),
    ] {
        assert_eq!(app.status(peer, host, TOKEN).await, 401, "{peer} {host}");
    }

    let single = App::listening_on("192.168.1.5");
    assert_eq!(single.status("192.168.1.5", LAN, TOKEN).await, 200);
    assert_eq!(single.status(PHONE, LAN, TOKEN).await, 401);
}

#[tokio::test]
async fn the_one_time_code_works_on_this_machine_only() {
    let app = App::new();
    let exchange = |peer, host| Call {
        method: Method::POST,
        path: "/api/session",
        body: json!({ "code": CODE }).to_string(),
        ..Call::get(peer, host, None)
    };

    let remote = app.call(exchange(PHONE, LAN)).await;
    assert_error(remote, 401, "AUTH.PASSWORD_REQUIRED").await;

    let local = app.call(exchange(LOOPBACK, LOCAL)).await;
    assert_eq!(json_body(&text(local).await), json!({ "token": TOKEN }));
}

#[tokio::test]
async fn only_addresses_and_declared_names_are_accepted_as_host() {
    let app = App::new();
    let token = app.log_in().await;

    for host in [
        LAN,
        LOCAL,
        "10.0.0.8:7432",
        "[2001:db8::1]:7432",
        "db.example.com",
        "DB.example.com",
        "db.example.com:8443",
    ] {
        assert_eq!(app.status(PHONE, host, &token).await, 200, "{host}");
    }
    for host in [
        "",
        "evil.example",
        "evil.example:7432",
        "db.example.com.evil.example",
        "evil.db.example.com",
        "db.example.com:",
        "db.example.com:x",
        "user@db.example.com",
        "192.168.1.5",
        "192.168.1.5:80",
        "192.168.1.5:7432.evil.example",
        "192.168.1.5.evil.example:7432",
        "0.0.0.0:7432",
        "0x7f.1:7432",
        "2130706433:7432",
        "[::1:7432",
        "[::1]7432",
        "[evil.example]:7432",
    ] {
        for path in [HEALTH, "/"] {
            let call = Call {
                path,
                ..Call::get(PHONE, host, Some(&token))
            };
            assert_error(app.call(call).await, 403, "AUTH.FORBIDDEN_ORIGIN").await;
        }
    }
}

#[tokio::test]
async fn the_origin_has_to_match_the_host() {
    let app = App::new();
    let token = app.log_in().await;
    let status = async |host, origin| {
        let call = Call {
            origin: Some(origin),
            ..Call::get(PHONE, host, Some(&token))
        };
        app.call(call).await.status().as_u16()
    };

    for (host, origin) in [
        (LAN, "http://192.168.1.5:7432"),
        (PROXIED, "https://db.example.com"),
        (PROXIED, "http://db.example.com"),
        ("db.example.com:8443", "https://db.example.com:8443"),
    ] {
        assert_eq!(status(host, origin).await, 200, "{host} {origin}");
    }
    for (host, origin) in [
        (LAN, "http://192.168.1.6:7432"),
        (LAN, "http://192.168.1.5:3000"),
        (LAN, "https://192.168.1.5:7432"),
        (LAN, "https://db.example.com"),
        (LAN, "http://evil.example"),
        (LAN, "null"),
        (LAN, ""),
        (LOCAL, "http://localhost:7432"),
        (PROXIED, "https://db.example.com:8443"),
        (PROXIED, "https://db.example.com.evil.example"),
        (PROXIED, "ftp://db.example.com"),
    ] {
        assert_eq!(status(host, origin).await, 403, "{host} {origin}");
    }
}

#[tokio::test]
async fn a_foreign_page_cannot_try_passwords() {
    let app = App::new();
    for (host, origin) in [
        ("evil.example:7432", "http://evil.example:7432"),
        (LAN, "http://evil.example"),
    ] {
        let call = Call {
            method: Method::POST,
            path: PASSWORD_API,
            origin: Some(origin),
            body: json!({ "password": app.password }).to_string(),
            ..Call::get(PHONE, host, None)
        };
        assert_error(app.call(call).await, 403, "AUTH.FORBIDDEN_ORIGIN").await;
    }
}

#[tokio::test]
async fn an_oversized_or_broken_password_request_is_invalid() {
    let app = App::new();
    for body in [
        json!({ "password": "x".repeat(5000) }).to_string(),
        json!({}).to_string(),
        "{".to_owned(),
    ] {
        let call = Call {
            method: Method::POST,
            path: PASSWORD_API,
            body,
            ..Call::get(PHONE, LAN, None)
        };
        assert_error(app.call(call).await, 400, "REQUEST.INVALID").await;
    }
}

fn sqlite(file: &Path) -> Value {
    json!({ "system": "sqlite", "server": file, "username": "" })
}

async fn post(app: &App, token: &str, path: &str, body: &Value) -> (u16, String) {
    let answer = app
        .call(Call {
            method: Method::POST,
            path,
            body: body.to_string(),
            ..Call::get(PHONE, LAN, Some(token))
        })
        .await;
    (answer.status().as_u16(), text(answer).await)
}

#[cfg(unix)]
#[tokio::test]
async fn only_sqlite_files_in_the_given_folders_open_over_the_network() {
    let refused = (403, error_body("CONNECTION.FILE_NOT_ALLOWED").to_string());
    let machine = Machine::new();
    for folder in ["shared", "shared-not", "real"] {
        fs::create_dir(machine.path(folder)).unwrap();
        fs::write(machine.path(folder).join("a.db"), "").unwrap();
    }
    fs::write(machine.path("secret.db"), "").unwrap();
    symlink(machine.path("real"), machine.path("linked")).unwrap();
    symlink(machine.path("secret.db"), machine.path("shared/outside.db")).unwrap();
    symlink(machine.path("shared/a.db"), machine.path("inside.db")).unwrap();
    symlink(machine.path("real"), machine.path("shared/folder")).unwrap();

    let app = App::on_machine(&machine, "0.0.0.0", Vec::new());
    let token = app.log_in().await;
    for file in ["shared/a.db", "secret.db", "none.db"] {
        let login = sqlite(&machine.path(file));
        let answer = post(&app, &token, "/api/connections", &login).await;
        assert_eq!(answer, refused, "{file}");
    }

    let folders = vec![machine.path("shared"), machine.path("missing")];
    let app = App::on_machine(&machine, "0.0.0.0", folders);
    let token = app.log_in().await;
    for file in [
        "secret.db",
        "none.db",
        "shared/none.db",
        "shared-not/a.db",
        "shared/../secret.db",
        "shared/outside.db",
        "shared/folder/a.db",
    ] {
        let login = sqlite(&machine.path(file));
        let answer = post(&app, &token, "/api/connections", &login).await;
        assert_eq!(answer, refused, "{file}");
    }
    for file in ["shared/a.db", "real/../shared/a.db", "inside.db"] {
        let file = machine.path(file);
        let (status, answer) = post(&app, &token, "/api/connections", &sqlite(&file)).await;
        assert_eq!(status, 201, "{answer}");
        assert_eq!(json_body(&answer)["server"], json!(file));
    }

    let app = App::on_machine(&machine, "0.0.0.0", vec![machine.path("linked")]);
    let token = app.log_in().await;
    let file = sqlite(&machine.path("real/a.db"));
    let (status, answer) = post(&app, &token, "/api/connections", &file).await;
    assert_eq!(status, 201, "{answer}");
}

#[tokio::test]
async fn a_saved_sqlite_profile_follows_the_same_rule() {
    let refused = (403, error_body("CONNECTION.FILE_NOT_ALLOWED").to_string());
    let machine = Machine::new();
    fs::write(machine.path("secret.db"), "").unwrap();
    let profile = json!({
        "name": "Secret",
        "savePasswords": true,
        "connection": sqlite(&machine.path("secret.db")),
    });
    let local = machine.start();
    let (status, created) = call(&local, "POST", "/api/profiles", &profile.to_string()).await;
    assert_eq!(status, 201, "{created}");
    let created = json_body(&created);
    let id = created["id"].as_str().unwrap();
    let reopen = format!("/api/connections/{id}/databases");
    assert_eq!(call(&local, "GET", &reopen, "").await.0, 200);

    let app = App::on_machine(&machine, "0.0.0.0", Vec::new());
    let token = app.log_in().await;
    let connect = format!("/api/profiles/{id}/connect");
    assert_eq!(post(&app, &token, &connect, &json!({})).await, refused);
    let answer = app
        .call(Call {
            path: &reopen,
            ..Call::get(PHONE, LAN, Some(&token))
        })
        .await;
    assert_eq!(answer.status(), 403);
    assert_eq!(text(answer).await, refused.1);

    let app = App::on_machine(&machine, "0.0.0.0", vec![machine.path("")]);
    let token = app.log_in().await;
    assert_eq!(post(&app, &token, &connect, &json!({})).await.0, 201);
}

#[tokio::test]
async fn the_default_mode_has_no_password_api() {
    let router = Machine::new().start();
    for (method, token, status, code) in [
        ("POST", None, 401, "AUTH.TOKEN_REQUIRED"),
        ("POST", Some(TOKEN), 404, "ROUTE.NOT_FOUND"),
        ("DELETE", Some(TOKEN), 404, "ROUTE.NOT_FOUND"),
    ] {
        let mut request = Request::builder()
            .method(method)
            .uri(PASSWORD_API)
            .header("host", LOCAL)
            .header("content-type", "application/json");
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let body = Body::from(json!({ "password": new_password() }).to_string());
        let answer = router
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        assert_error(answer, status, code).await;
    }
}
