#![allow(dead_code)]

use std::{
    borrow::Cow,
    env, fs,
    io::{self, Write},
    path::PathBuf,
    sync::Arc,
};

use axum::{
    Extension, Router,
    body::Body,
    http::{Request, Response, request::Builder},
};
use http_body_util::BodyExt;
use ig_server::{LaunchCode, Local, NetworkAccess, ServerConfig, Store, build_router};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

pub const TOKEN: &str = "test-token";
pub const HOST: &str = "127.0.0.1:7432";

pub fn test_postgres_url() -> Option<String> {
    let url = env::var("TEST_POSTGRES_URL").ok();
    if url.is_none() {
        io::stderr()
            .write_all(b"SKIPPED: TEST_POSTGRES_URL is not set, run `make test-db`\n")
            .unwrap();
    }
    url
}

fn load_asset(path: &str) -> Option<Cow<'static, [u8]>> {
    let content = match path {
        "index.html" => "<title>index</title>",
        "assets/index-abc123.js" => "export {}",
        "favicon.svg" => "<svg/>",
        _ => return None,
    };
    Some(Cow::Borrowed(content.as_bytes()))
}

#[derive(Clone)]
pub struct Machine(Arc<TempDir>);

impl Machine {
    pub fn new() -> Self {
        let machine = Self(Arc::new(tempfile::tempdir().unwrap()));
        fs::create_dir(machine.path(".ssh")).unwrap();
        machine
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    pub fn start(&self) -> Router {
        self.start_with(None)
    }

    pub fn start_with(&self, launch_code: Option<LaunchCode>) -> Router {
        self.start_on(None, launch_code)
    }

    pub fn start_on(
        &self,
        network: Option<NetworkAccess>,
        launch_code: Option<LaunchCode>,
    ) -> Router {
        build_router(ServerConfig {
            port: 7432,
            token: TOKEN.to_owned(),
            launch_code,
            network,
            assets: load_asset,
            store: Store::new(self.path("config")),
            ssh: Local {
                home: self.path(""),
                user: "app".to_owned(),
                agent: None,
            },
        })
        .layer(Extension(self.clone()))
    }
}

pub fn router() -> Router {
    Machine::new().start()
}

pub fn get(path: &str) -> Builder {
    Request::get(path).header("host", HOST)
}

pub async fn send(request: Builder) -> Response<Body> {
    let request = request.body(Body::empty()).unwrap();
    router().oneshot(request).await.unwrap()
}

pub async fn call(router: &Router, method: &str, path: &str, body: &str) -> (u16, String) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("host", HOST)
        .header("authorization", format!("Bearer {TOKEN}"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_owned()))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    (response.status().as_u16(), text(response).await)
}

pub async fn text(response: Response<Body>) -> String {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8(bytes.to_vec()).unwrap()
}

pub fn json_body(body: &str) -> Value {
    serde_json::from_str(body).unwrap()
}

pub fn error_body(code: &str) -> Value {
    json!({ "error": { "code": code } })
}

pub async fn assert_error(response: Response<Body>, status: u16, code: &str) {
    assert_eq!(response.status(), status);
    assert_eq!(json_body(&text(response).await), error_body(code));
}
