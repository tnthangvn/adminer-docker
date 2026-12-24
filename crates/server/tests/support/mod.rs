#![allow(dead_code)]

use std::borrow::Cow;

use axum::{
    body::Body,
    http::{Request, Response, request::Builder},
};
use http_body_util::BodyExt;
use ig_server::{ServerConfig, build_router};
use tower::ServiceExt;

pub const TOKEN: &str = "test-token";
pub const HOST: &str = "127.0.0.1:7432";

fn load_asset(path: &str) -> Option<Cow<'static, [u8]>> {
    let content = match path {
        "index.html" => "<title>index</title>",
        "assets/index-abc123.js" => "export {}",
        "favicon.svg" => "<svg/>",
        _ => return None,
    };
    Some(Cow::Borrowed(content.as_bytes()))
}

pub fn get(path: &str) -> Builder {
    Request::get(path).header("host", HOST)
}

pub async fn send(request: Builder) -> Response<Body> {
    let router = build_router(ServerConfig {
        port: 7432,
        token: TOKEN.to_owned(),
        assets: load_asset,
    });
    let request = request.body(Body::empty()).unwrap();
    router.oneshot(request).await.unwrap()
}

pub async fn text(response: Response<Body>) -> String {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8(bytes.to_vec()).unwrap()
}

pub async fn assert_error(response: Response<Body>, status: u16, code: &str) {
    assert_eq!(response.status(), status);
    let body: serde_json::Value = serde_json::from_str(&text(response).await).unwrap();
    assert_eq!(body, serde_json::json!({ "error": { "code": code } }));
}
