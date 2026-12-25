mod support;

use std::time::Duration;

use axum::{Router, body::Body, http::Request};
use ig_server::LaunchCode;
use serde_json::json;
use support::{HOST, Machine, TOKEN, assert_error, json_body, text};
use tower::ServiceExt;

const CODE: &str = "one-time-code";

fn router() -> Router {
    Machine::new().start_with(Some(LaunchCode::new(CODE.to_owned())))
}

async fn exchange(
    router: &Router,
    code: &str,
    headers: &[(&str, &str)],
) -> axum::http::Response<Body> {
    let mut request = Request::post("/api/session").header("content-type", "application/json");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let body = Body::from(json!({ "code": code }).to_string());
    router
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap()
}

const LOCAL: &[(&str, &str)] = &[("host", HOST), ("origin", "http://127.0.0.1:7432")];

#[tokio::test]
async fn trades_the_code_for_the_token_once() {
    let router = router();

    let answer = exchange(&router, CODE, LOCAL).await;
    assert_eq!(answer.status(), 200);
    assert_eq!(answer.headers()["cache-control"], "no-store");
    assert_eq!(json_body(&text(answer).await), json!({ "token": TOKEN }));

    let again = exchange(&router, CODE, LOCAL).await;
    assert_error(again, 401, "AUTH.TOKEN_REQUIRED").await;
}

#[tokio::test]
async fn a_wrong_code_does_not_use_up_the_right_one() {
    let router = router();

    for wrong in ["", "one-time-cod", TOKEN] {
        let answer = exchange(&router, wrong, LOCAL).await;
        assert_error(answer, 401, "AUTH.TOKEN_REQUIRED").await;
    }

    assert_eq!(exchange(&router, CODE, LOCAL).await.status(), 200);
}

#[tokio::test(start_paused = true)]
async fn the_code_expires_after_a_minute() {
    let (in_time, too_late) = (router(), router());

    tokio::time::advance(Duration::from_secs(59)).await;
    assert_eq!(exchange(&in_time, CODE, LOCAL).await.status(), 200);

    tokio::time::advance(Duration::from_secs(1)).await;
    let answer = exchange(&too_late, CODE, LOCAL).await;
    assert_error(answer, 401, "AUTH.TOKEN_REQUIRED").await;
}

#[tokio::test]
async fn a_renewed_code_replaces_the_old_one() {
    let launch_code = LaunchCode::new(CODE.to_owned());
    let router = Machine::new().start_with(Some(launch_code.clone()));
    assert_eq!(exchange(&router, CODE, LOCAL).await.status(), 200);

    launch_code.renew("second-code".to_owned());

    let old = exchange(&router, CODE, LOCAL).await;
    assert_error(old, 401, "AUTH.TOKEN_REQUIRED").await;
    let new = exchange(&router, "second-code", LOCAL).await;
    assert_eq!(new.status(), 200);
}

#[tokio::test]
async fn foreign_pages_cannot_use_the_code() {
    let router = router();
    let foreign: [&[(&str, &str)]; 3] = [
        &[("host", "evil.example")],
        &[("host", HOST), ("origin", "http://evil.example")],
        &[("host", HOST), ("origin", "null")],
    ];

    for headers in foreign {
        let answer = exchange(&router, CODE, headers).await;
        assert_error(answer, 403, "AUTH.FORBIDDEN_ORIGIN").await;
    }

    assert_eq!(exchange(&router, CODE, LOCAL).await.status(), 200);
}

#[tokio::test]
async fn refuses_every_code_when_no_link_was_opened() {
    let answer = exchange(&Machine::new().start(), "", LOCAL).await;

    assert_error(answer, 401, "AUTH.TOKEN_REQUIRED").await;
}
