mod support;

use axum::http::Request;
use support::{HOST, TOKEN, assert_error, get, send, text};

const HEALTH: &str = "/api/health";

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

#[tokio::test]
async fn accepts_bearer_token_from_both_local_hosts() {
    for host in [HOST, "localhost:7432"] {
        let request = Request::get(HEALTH)
            .header("host", host)
            .header("origin", format!("http://{host}"))
            .header("authorization", bearer(TOKEN));

        let response = send(request).await;

        assert_eq!(response.status(), 200);
        assert_eq!(response.headers()["cache-control"], "no-store");
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(
            text(response).await,
            format!(r#"{{"version":"{version}"}}"#)
        );
    }
}

#[tokio::test]
async fn accepts_session_cookie_among_others() {
    let cookie = format!("theme=dark; ig_session_7432={TOKEN}");

    let response = send(get(HEALTH).header("cookie", cookie)).await;

    assert_eq!(response.status(), 200);
}

#[tokio::test]
async fn rejects_missing_or_wrong_token() {
    let requests = [
        get(HEALTH),
        get(HEALTH).header("authorization", bearer("wrong")),
        get(HEALTH).header("authorization", bearer("")),
        get(HEALTH).header("authorization", TOKEN),
        get(HEALTH).header("cookie", "ig_session_7432=wrong"),
        get(HEALTH).header("cookie", format!("ig_session_9999={TOKEN}")),
        get(&format!("{HEALTH}?token={TOKEN}")),
        get("/api/unknown"),
        get("/api/"),
    ];

    for request in requests {
        let response = send(request).await;
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert_error(response, 401, "AUTH.TOKEN_REQUIRED").await;
    }
}

#[tokio::test]
async fn rejects_foreign_host_even_with_token() {
    let foreign_hosts = [
        "evil.example",
        "evil.example:7432",
        "127.0.0.1",
        "127.0.0.1:80",
        "127.0.0.1:7432.evil.example",
        "0.0.0.0:7432",
    ];

    for host in foreign_hosts {
        for path in [HEALTH, "/", "/favicon.svg"] {
            let request = Request::get(path)
                .header("host", host)
                .header("authorization", bearer(TOKEN));
            assert_error(send(request).await, 403, "AUTH.FORBIDDEN_ORIGIN").await;
        }
    }
    let without_host = Request::get(HEALTH).header("authorization", bearer(TOKEN));
    assert_error(send(without_host).await, 403, "AUTH.FORBIDDEN_ORIGIN").await;
}

#[tokio::test]
async fn rejects_foreign_origin_even_with_token() {
    let foreign_origins = [
        "http://evil.example",
        "https://127.0.0.1:7432",
        "http://localhost:3000",
        "http://127.0.0.1:7432.evil.example",
        "null",
    ];

    for origin in foreign_origins {
        let request = get(HEALTH)
            .header("origin", origin)
            .header("authorization", bearer(TOKEN));
        assert_error(send(request).await, 403, "AUTH.FORBIDDEN_ORIGIN").await;
    }
}

#[tokio::test]
async fn answers_unknown_api_routes_with_json() {
    for path in ["/api", "/api/", "/api/unknown", "/api/unknown/logo.svg"] {
        let request = get(path).header("authorization", bearer(TOKEN));
        assert_error(send(request).await, 404, "ROUTE.NOT_FOUND").await;
    }
    let wrong_method = Request::post(HEALTH)
        .header("host", HOST)
        .header("authorization", bearer(TOKEN));
    assert_error(send(wrong_method).await, 404, "ROUTE.NOT_FOUND").await;
}
