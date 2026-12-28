mod support;

use std::{
    env,
    io::{self, Write},
};

use axum::Router;
use serde_json::{Value, json};
use support::{call, error_body, json_body, router};

struct Api {
    router: Router,
    connection: String,
    opened: Value,
}

impl Api {
    async fn open() -> Option<Self> {
        let Ok(server) = env::var("TEST_REDIS") else {
            io::stderr()
                .write_all(b"SKIPPED: TEST_REDIS is not set, run `make test-db`\n")
                .unwrap();
            return None;
        };
        let request = json!({
            "system": "redis",
            "server": server,
            "username": "",
            "password": "",
            "database": "1",
        });
        let router = router();
        let (status, answer) =
            call(&router, "POST", "/api/connections", &request.to_string()).await;
        assert_eq!(status, 201, "{answer}");
        let opened = json_body(&answer);
        Some(Self {
            connection: format!("/api/connections/{}", opened["id"].as_str().unwrap()),
            opened,
            router,
        })
    }

    async fn send(&self, method: &str, path: &str, body: Value) -> (u16, Value) {
        let path = format!("{}/{path}", self.connection);
        let (status, answer) = call(&self.router, method, &path, &body.to_string()).await;
        let answer = if answer.is_empty() {
            Value::Null
        } else {
            json_body(&answer)
        };
        (status, answer)
    }

    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        self.send("POST", &format!("redis/1/{path}"), body).await
    }
}

fn text(text: &str) -> Value {
    json!({ "text": text, "encoding": "utf8" })
}

fn entry(field: Option<&str>, value: &str) -> Value {
    json!({
        "field": field.map(text),
        "value": text(value),
        "score": null,
        "id": null,
        "truncated": false,
    })
}

#[tokio::test]
async fn edits_keys_over_http() {
    let Some(api) = Api::open().await else { return };
    assert_eq!(api.opened["system"], "redis");
    assert_eq!(api.opened["database"], "1");
    assert_eq!(
        api.opened["capabilities"],
        json!({
            "sql": false,
            "schemas": false,
            "structure": false,
            "alter": false,
            "keys": true,
            "regex": false,
            "dropDatabases": false, "createDatabases": false, "serverSql": false,
            "dump": false,
        })
    );
    assert_eq!(
        api.post("command", json!({ "command": "FLUSHDB" })).await.0,
        200
    );

    let mut write = json!({
        "key": text("user:1"),
        "type": "hash",
        "entries": [entry(Some("name"), "An"), entry(Some("age"), "20")],
        "ttlMs": 60000,
        "mode": "create",
    });
    assert_eq!(
        api.post("keys/set", write.clone()).await,
        (204, Value::Null)
    );
    let again = api.post("keys/set", write.clone()).await;
    assert_eq!(again, (409, error_body("KEY.EXISTS")));
    write["type"] = "other".into();
    let other = api.post("keys/set", write).await;
    assert_eq!(other, (422, error_body("KEY.WRONG_TYPE")));

    let patch = json!({
        "key": text("user:1"),
        "original": [entry(Some("name"), "An")],
        "put": [entry(Some("name"), "Bình")],
        "remove": [entry(Some("age"), "20")],
    });
    let patched = api
        .send("PATCH", "redis/1/keys/entries", patch.clone())
        .await;
    assert_eq!(patched, (200, json!({ "affected": 2 })));
    let stale = api.send("PATCH", "redis/1/keys/entries", patch).await;
    assert_eq!(stale, (409, error_body("ROW.CHANGED")));
    let add = json!({
        "key": text("user:1"),
        "put": [],
        "add": [entry(Some("name"), "Chi")],
        "remove": [],
    });
    let taken = api.send("PATCH", "redis/1/keys/entries", add).await;
    assert_eq!(taken, (409, error_body("KEY.FIELD_EXISTS")));

    let expire = json!({ "key": text("user:1"), "ttlMs": null });
    assert_eq!(api.post("keys/expire", expire).await.0, 204);
    let rename = json!({ "key": text("user:1"), "to": text("user:2"), "overwrite": false });
    assert_eq!(api.post("keys/rename", rename.clone()).await.0, 204);
    let gone = api.post("keys/rename", rename).await;
    assert_eq!(gone, (404, error_body("KEY.NOT_FOUND")));

    let search = json!({ "match": "user:*", "type": "hash", "cursor": null, "limit": 10 });
    let (status, page) = api.post("keys/search", search).await;
    assert_eq!(status, 200, "{page}");
    let key = &page["keys"][0];
    assert_eq!(page["cursor"], Value::Null);
    let bytes = &key["bytes"];
    assert!(bytes.is_u64());
    assert_eq!(
        key,
        &json!({ "key": text("user:2"), "type": "hash", "ttlMs": null, "bytes": bytes })
    );

    let read = json!({ "key": text("user:2"), "cursor": null, "limit": 10, "textLimit": 100 });
    let (status, content) = api.post("keys/get", read).await;
    assert_eq!(status, 200, "{content}");
    assert_eq!(
        content,
        json!({
            "key": key,
            "length": 1,
            "entries": [entry(Some("name"), "Bình")],
            "cursor": null,
        })
    );

    let (status, overview) = api.send("GET", "redis", Value::Null).await;
    assert_eq!(status, 200);
    assert_eq!(overview["databases"][1], json!({ "index": 1, "keys": 1 }));
    assert!(overview["version"].is_string());
    assert!(overview["usedMemoryBytes"].is_u64());

    let delete = json!({ "keys": [text("user:2"), text("user:3")] });
    let deleted = api.post("keys/delete", delete).await;
    assert_eq!(deleted, (200, json!({ "affected": 1 })));

    let (status, reply) = api
        .post("command", json!({ "command": "SET \"a b\" 1" }))
        .await;
    assert_eq!((status, &reply["reply"]), (200, &json!("OK")));
    assert!(reply["elapsedMs"].is_u64());
}

#[tokio::test]
async fn refuses_what_redis_does_not_have() {
    let Some(api) = Api::open().await else { return };
    for path in [
        "databases",
        "databases/1/schemas",
        "databases/1/schemas/-/tables",
        "databases/1/schemas/-/graph",
        "databases/1/schemas/-/tables/a/structure",
        "databases/1/schemas/-/tables/a/columns",
    ] {
        let answer = api.send("GET", path, Value::Null).await;
        assert_eq!(
            answer,
            (422, error_body("CONNECTION.UNSUPPORTED")),
            "{path}"
        );
    }

    let command = json!({ "command": "PING" });
    let named = api
        .send("POST", "redis/main/command", command.clone())
        .await;
    assert_eq!(named, (400, error_body("REQUEST.INVALID")));
    let (status, answer) = api.send("POST", "redis/99/command", command).await;
    assert_eq!(status, 422);
    assert_eq!(answer["error"]["code"], "CONNECTION.DATABASE_NOT_FOUND");
    let blocked = api.post("command", json!({ "command": "MONITOR" })).await;
    assert_eq!(blocked.1["error"]["code"], "QUERY.FAILED");
}
