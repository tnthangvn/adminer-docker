mod support;

use std::fs;

use axum::{
    Router,
    body::Body,
    http::{Request, Response},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use support::{HOST, Machine, TOKEN, call, error_body, json_body};
use tower::ServiceExt;

const SETUP: &str = "\
CREATE TABLE \"ảnh/1\" (id INTEGER PRIMARY KEY, raw BLOB, note TEXT);
INSERT INTO \"ảnh/1\" VALUES (1, x'00ff27', 'x'), (2, NULL, NULL), (3, x'', '');";
const FIRST: &str = "column=raw&key=%7B%22id%22%3A%221%22%7D";
const SECOND: &str = "column=raw&key=%7B%22id%22%3A%222%22%7D";
const THIRD: &str = "column=raw&key=%7B%22id%22%3A%223%22%7D";

struct Api {
    router: Router,
    database: String,
    table: String,
}

impl Api {
    async fn open() -> Self {
        let machine = Machine::new();
        let file = machine.path("shop.db");
        fs::write(&file, "").unwrap();
        let router = machine.start();
        let login = json!({
            "system": "sqlite", "server": file, "username": "", "password": null,
        });
        let (_, answer) = call(&router, "POST", "/api/connections", &login.to_string()).await;
        let connection = json_body(&answer);
        assert_eq!(connection["capabilities"]["regex"], false);
        let id = connection["id"].as_str().unwrap();
        let database = format!("/api/connections/{id}/databases/main");
        let import = format!("{database}/import?schema=-&stopOnError=true&transaction=true");
        let (status, answer) = call(&router, "POST", &import, SETUP).await;
        assert_eq!(status, 200, "{answer}");
        Self {
            table: format!("{database}/schemas/-/tables/%E1%BA%A3nh%2F1"),
            database,
            router,
        }
    }

    async fn send(&self, method: &str, path: &str, body: impl Into<Body>) -> Response<Body> {
        let request = Request::builder()
            .method(method)
            .uri(format!("{}/rows/{path}", self.table))
            .header("host", HOST)
            .header("authorization", format!("Bearer {TOKEN}"))
            .body(body.into())
            .unwrap();
        self.router.clone().oneshot(request).await.unwrap()
    }

    async fn json(&self, method: &str, path: &str, body: impl Into<Body>) -> (u16, Value) {
        let response = self.send(method, path, body).await;
        let status = response.status().as_u16();
        (status, json_body(&support::text(response).await))
    }

    async fn content(&self, cell: &str) -> Vec<u8> {
        let response = self.send("GET", &format!("file?{cell}"), "").await;
        assert_eq!(response.status(), 200);
        let body = response.into_body().collect().await.unwrap();
        body.to_bytes().to_vec()
    }

    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        let (status, answer) = call(&self.router, "POST", path, &body.to_string()).await;
        (status, json_body(&answer))
    }
}

#[tokio::test]
async fn saves_and_replaces_a_file() {
    let api = Api::open().await;
    let response = api.send("GET", &format!("file?{FIRST}"), "").await;
    assert_eq!(response.status(), 200);
    let headers = response.headers();
    assert_eq!(headers["content-type"], "application/octet-stream");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    let disposition = headers["content-disposition"].to_str().unwrap();
    assert!(disposition.starts_with("attachment"), "{disposition}");
    assert!(disposition.contains("-raw.bin"), "{disposition}");
    assert_eq!(api.content(FIRST).await, [0, 255, 39]);
    assert!(api.content(THIRD).await.is_empty());

    let missing = (404, error_body("ROW.NOT_FOUND"));
    assert_eq!(
        api.json("GET", &format!("file?{SECOND}"), "").await,
        missing
    );
    let version = format!("file/version?{SECOND}");
    let empty = json!({ "bytes": null, "version": "null" });
    assert_eq!(api.json("GET", &version, "").await, (200, empty));

    let big: Vec<u8> = (0..5_000_001_u32).map(|n| (n * 7 / 3) as u8).collect();
    let put = format!("file?{SECOND}&version=null");
    let saved = api.json("PUT", &put, big.clone()).await;
    assert_eq!(saved, (200, json!({ "affected": 1 })));
    assert!(api.content(SECOND).await == big);
    let changed = (409, error_body("ROW.CHANGED"));
    assert_eq!(api.json("PUT", &put, "mine").await, changed);
    assert!(api.content(SECOND).await == big);
}

#[tokio::test]
async fn refuses_what_it_cannot_save() {
    let api = Api::open().await;
    let invalid = (400, error_body("REQUEST.INVALID"));
    for path in [
        "file?column=raw&key=1",
        "file?column=raw",
        "file?column=note&key=%7B%22id%22%3A%221%22%7D",
    ] {
        assert_eq!(api.json("GET", path, "").await, invalid, "{path}");
    }
    let put = format!("file?{SECOND}&version=null");
    let largest = 64 * 1024 * 1024;
    assert_eq!(api.json("PUT", &put, vec![1; largest + 1]).await, invalid);
    assert_eq!(api.json("PUT", &put, vec![1; largest]).await.0, 200);
}

#[tokio::test]
async fn limits_the_length_of_regexes_and_expressions() {
    let api = Api::open().await;
    let invalid = (400, error_body("REQUEST.INVALID"));
    let unsupported = (422, error_body("CONNECTION.UNSUPPORTED"));
    for (length, expected) in [(1000, unsupported), (1001, invalid.clone())] {
        let regex = "đ".repeat(length);
        let filters = json!([{ "column": "note", "op": "matches", "value": regex }]);
        let search = json!({
            "filters": filters, "sorts": [], "columns": null,
            "limit": 10, "offset": 0, "textLimit": 100,
        });
        let export = json!({
            "scope": {
                "schema": "-",
                "tables": [{ "name": "ảnh/1", "structure": false, "data": true }],
            },
            "format": "csv", "gzip": false, "dropExisting": false, "filters": filters,
        });
        for (path, body) in [
            (format!("{}/rows/search", api.table), search),
            (
                format!("{}/rows/count", api.table),
                json!({ "filters": filters }),
            ),
            (format!("{}/export", api.database), export),
        ] {
            assert_eq!(api.post(&path, body).await, expected, "{path}");
        }
    }
    let rows = format!("{}/rows", api.table);
    let insert = |spaces: usize| {
        let sql = format!("1{}", " ".repeat(spaces));
        json!({ "values": { "note": { "kind": "expression", "sql": sql } } })
    };
    assert_eq!(api.post(&rows, insert(10_000)).await, invalid);
    assert_eq!(api.post(&rows, insert(9_999)).await.0, 201);
}
