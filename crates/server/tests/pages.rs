mod support;

use support::{TOKEN, get, send, text};

#[tokio::test]
async fn exchanges_the_url_token_for_a_session_cookie() {
    let response = send(get(&format!("/?token={TOKEN}"))).await;

    assert_eq!(response.status(), 303);
    assert_eq!(response.headers()["location"], "/");
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(
        response.headers()["set-cookie"],
        "ig_session_7432=test-token; HttpOnly; SameSite=Strict; Path=/"
    );
}

#[tokio::test]
async fn shows_the_page_without_a_cookie_when_the_url_token_is_wrong() {
    for path in ["/", "/?token=wrong", "/?token=", "/?token=a&token=b"] {
        let response = send(get(path)).await;

        assert_eq!(response.status(), 200, "{path}");
        assert!(!response.headers().contains_key("set-cookie"));
        assert_eq!(text(response).await, "<title>index</title>");
    }
}

#[tokio::test]
async fn serves_index_for_client_side_routes() {
    for path in ["/", "/connections", "/browse/public/users"] {
        let response = send(get(path)).await;

        assert_eq!(response.status(), 200, "{path}");
        assert_eq!(response.headers()["content-type"], "text/html");
        assert_eq!(response.headers()["cache-control"], "no-cache");
    }
}

#[tokio::test]
async fn caches_hashed_assets_only() {
    let hashed = send(get("/assets/index-abc123.js")).await;
    let unhashed = send(get("/favicon.svg")).await;

    assert_eq!(hashed.headers()["content-type"], "text/javascript");
    assert_eq!(
        hashed.headers()["cache-control"],
        "public, max-age=31536000, immutable"
    );
    assert_eq!(unhashed.headers()["content-type"], "image/svg+xml");
    assert_eq!(unhashed.headers()["cache-control"], "no-cache");
}

#[tokio::test]
async fn does_not_replace_missing_files_with_the_index() {
    let response = send(get("/assets/missing.js")).await;

    assert_eq!(response.status(), 404);
}

#[tokio::test]
async fn sends_security_headers_everywhere() {
    for path in ["/", "/assets/index-abc123.js", "/api/health"] {
        let response = send(get(path)).await;
        let headers = response.headers();

        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert_eq!(headers["referrer-policy"], "no-referrer");
        assert_eq!(
            headers["content-security-policy"],
            "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
             base-uri 'self'; form-action 'self'; frame-ancestors 'none'"
        );
    }
}
