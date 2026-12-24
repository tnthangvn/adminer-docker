mod support;

use axum::http::Request;
use serde_json::json;
use support::{HOST, TOKEN, assert_error, call, error_body, json_body, router, send};
use tokio::net::TcpListener;

fn login(server: &str) -> String {
    json!({
        "system": "postgresql",
        "server": server,
        "username": "user",
        "password": "secret",
    })
    .to_string()
}

#[tokio::test]
async fn answers_invalid_bodies_with_json_and_without_the_values() {
    let bodies = [
        "",
        "not json",
        "{}",
        r#"{"system":"oracle","server":"","username":"user","password":"secret"}"#,
        r#"{"system":"postgresql","server":"","username":"user","password":["secret"]}"#,
        r#"{"system":"postgresql","server":"","username":["user"],"password":"secret"}"#,
        &login("db:0"),
        &login("postgres://user:secret@db/app"),
    ];

    for body in bodies {
        let (status, answer) = call(&router(), "POST", "/api/connections", body).await;

        assert_eq!(status, 400, "{body}");
        assert_eq!(json_body(&answer), error_body("REQUEST.INVALID"));
    }
}

#[tokio::test]
async fn answers_a_missing_content_type_with_json() {
    let request = Request::post("/api/connections")
        .header("host", HOST)
        .header("authorization", format!("Bearer {TOKEN}"));

    assert_error(send(request).await, 400, "REQUEST.INVALID").await;
}

#[tokio::test]
async fn answers_badly_encoded_paths_with_json() {
    for path in ["%FF", "%FF/databases", "a/databases/%FF/schemas"] {
        let path = format!("/api/connections/{path}");
        let (status, answer) = call(&router(), "GET", &path, "").await;

        assert_eq!(status, 400, "{path}");
        assert_eq!(json_body(&answer), error_body("REQUEST.INVALID"));
    }
}

#[tokio::test]
async fn reports_unknown_connections() {
    let requests = [
        ("GET", "/api/connections/unknown"),
        ("DELETE", "/api/connections/unknown"),
        ("GET", "/api/connections/unknown/databases"),
        ("GET", "/api/connections/unknown/databases/a/schemas"),
        (
            "GET",
            "/api/connections/unknown/databases/a/schemas/b/tables",
        ),
    ];

    for (method, path) in requests {
        let (status, answer) = call(&router(), method, path, "").await;

        assert_eq!(status, 404, "{method} {path}");
        assert_eq!(json_body(&answer), error_body("CONNECTION.NOT_FOUND"));
    }
}

#[tokio::test]
async fn reports_an_unreachable_server() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    drop(listener);

    let (status, answer) = call(&router(), "POST", "/api/connections", &login(&address)).await;

    assert_eq!(status, 502);
    assert_eq!(json_body(&answer), error_body("CONNECTION.UNREACHABLE"));
}
