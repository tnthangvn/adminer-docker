mod support;

use axum::Router;
use serde_json::{Value, json};
use support::{call, error_body, json_body, router, test_postgres_url};
use tokio_postgres::NoTls;

const SETUP: &str = r#"
DROP SCHEMA IF EXISTS "bán hàng" CASCADE;
CREATE SCHEMA "bán hàng";
CREATE TABLE "bán hàng"."đơn/1" (id bigint PRIMARY KEY, note text, day date);
INSERT INTO "bán hàng"."đơn/1" VALUES (9007199254740993, 'một', '2026-01-02'), (2, NULL, NULL);
CREATE TABLE "bán hàng".keyless (note text)"#;

struct Api {
    router: Router,
    schema: String,
}

impl Api {
    async fn open(url: &str) -> Self {
        let (client, connection) = tokio_postgres::connect(url, NoTls).await.unwrap();
        tokio::spawn(connection);
        client.batch_execute(SETUP).await.unwrap();
        let (credentials, address) = url
            .strip_prefix("postgres://")
            .and_then(|rest| rest.split_once('@'))
            .unwrap();
        let (username, password) = credentials.split_once(':').unwrap();
        let login = json!({
            "system": "postgresql",
            "server": address.split('/').next().unwrap(),
            "username": username,
            "password": password,
            "database": "postgres",
        });
        let router = router();
        let (_, answer) = call(&router, "POST", "/api/connections", &login.to_string()).await;
        let connection = json_body(&answer);
        let id = connection["id"].as_str().unwrap();
        Self {
            schema: format!(
                "/api/connections/{id}/databases/postgres/schemas/b%C3%A1n%20h%C3%A0ng"
            ),
            router,
        }
    }

    async fn send(&self, method: &str, path: &str, body: Value) -> (u16, Value) {
        let path = format!("{}{path}", self.schema);
        let (status, answer) = call(&self.router, method, &path, &body.to_string()).await;
        (status, json_body(&answer))
    }
}

#[tokio::test]
async fn reads_and_changes_rows() {
    let Some(url) = test_postgres_url() else {
        return;
    };
    let api = Api::open(&url).await;
    let table = "/tables/%C4%91%C6%A1n%2F1";
    let rows = format!("{table}/rows");
    let search = |filters: Value, limit: u32| {
        json!({
            "filters": filters, "sorts": [{ "column": "id", "descending": true }],
            "columns": ["note", "day"], "limit": limit, "offset": 0, "textLimit": 2,
        })
    };

    let (status, columns) = api
        .send("GET", &format!("{table}/columns"), json!({}))
        .await;
    assert_eq!(status, 200);
    assert_eq!(
        (&columns["kind"], &columns["rowKey"]),
        (&json!("table"), &json!(["id"]))
    );
    assert_eq!(
        columns["columns"][0],
        json!({
            "name": "id", "type": "bigint", "kind": "number", "nullable": false,
            "primaryKey": true, "hasDefault": false, "generated": false, "comment": null,
            "enumValues": null, "references": null,
        })
    );

    let path = format!("{rows}/search");
    let (status, mut page) = api.send("POST", &path, search(json!([]), 1)).await;
    assert_eq!(status, 200);
    assert!(page["elapsedMs"].take().is_u64());
    assert_eq!(
        page,
        json!({
            "columns": ["note", "day"],
            "rows": [[
                { "text": "mộ", "truncated": true }, { "text": "20", "truncated": true },
            ]],
            "keys": [{ "id": "9007199254740993" }],
            "hasMore": true,
            "sql": "SELECT note, day FROM \"bán hàng\".\"đơn/1\" ORDER BY id DESC LIMIT 1",
            "elapsedMs": null,
        })
    );
    let is_null = json!([{ "column": null, "op": "isNull", "value": null }]);
    let (_, page) = api.send("POST", &path, search(is_null.clone(), 10)).await;
    assert_eq!(page["rows"], json!([[null, null]]));
    let (status, count) = api
        .send(
            "POST",
            &format!("{rows}/count"),
            json!({ "filters": is_null }),
        )
        .await;
    assert_eq!((status, count), (200, json!({ "count": 1, "exact": true })));

    let values = json!({
        "id": { "kind": "expression", "sql": "1 + 2" }, "note": { "kind": "value", "text": "" },
        "day": { "kind": "null" },
    });
    let inserted = api.send("POST", &rows, json!({ "values": values })).await;
    assert_eq!(inserted, (201, json!({ "key": { "id": "3" } })));

    let change = json!({
        "keys": [{ "id": "3" }], "values": { "note": { "kind": "value", "text": "ba" } },
        "original": { "note": "", "day": null },
    });
    assert_eq!(
        api.send("PATCH", &rows, change.clone()).await,
        (200, json!({ "affected": 1 }))
    );
    assert_eq!(
        api.send("PATCH", &rows, change).await,
        (409, error_body("ROW.CHANGED"))
    );
    assert_eq!(
        api.send(
            "POST",
            &format!("{rows}/get"),
            json!({ "key": { "id": "3" } })
        )
        .await,
        (
            200,
            json!({ "cells": [
                { "text": "3", "truncated": false }, { "text": "ba", "truncated": false }, null,
            ] })
        )
    );

    let delete = format!("{rows}/delete");
    let keys = json!({ "keys": [{ "id": "2" }, { "id": "3" }] });
    assert_eq!(
        api.send("POST", &delete, keys.clone()).await,
        (200, json!({ "affected": 2 }))
    );
    assert_eq!(
        api.send("POST", &delete, keys).await,
        (404, error_body("ROW.NOT_FOUND"))
    );

    let found = api
        .send("GET", "/search?text=M%E1%BB%98T&limitPerTable=5", json!({}))
        .await;
    let matches = json!([{ "table": "đơn/1", "column": "note", "count": 1 }]);
    assert_eq!(found, (200, json!({ "matches": matches, "skipped": [] })));

    let large = "x".repeat(3 * 1024 * 1024);
    let values = json!({ "id": { "kind": "value", "text": "4" },
        "note": { "kind": "value", "text": large } });
    let (status, _) = api.send("POST", &rows, json!({ "values": values })).await;
    assert_eq!(status, 201);

    let action = json!({ "action": "drop", "tables": ["đơn/1"], "cascade": false });
    assert_eq!(
        api.send("POST", "/tables/actions", action.clone()).await,
        (
            200,
            json!({ "results": [{ "table": "đơn/1", "error": null }] })
        )
    );
    let (status, error) = api.send("POST", "/tables/actions", action).await;
    assert_eq!(
        (status, &error["error"]["code"]),
        (404, &json!("TABLE.NOT_FOUND"))
    );

    let refused = [
        (
            "GET",
            "/tables/nothing/columns",
            json!({}),
            404,
            "TABLE.NOT_FOUND",
        ),
        (
            "PATCH",
            "/tables/keyless/rows",
            json!({ "keys": [{ "note": "a" }], "values": { "note": { "kind": "default" } } }),
            422,
            "ROW.NO_KEY",
        ),
        (
            "POST",
            "/tables/keyless/rows/search",
            search(json!([]), 0),
            400,
            "REQUEST.INVALID",
        ),
        (
            "POST",
            "/tables/keyless/rows/search",
            search(json!([]), 1001),
            400,
            "REQUEST.INVALID",
        ),
        (
            "POST",
            "/tables/keyless/rows",
            json!({ "values": { "note": "a" } }),
            400,
            "REQUEST.INVALID",
        ),
        (
            "GET",
            "/search?text=&limitPerTable=5",
            json!({}),
            400,
            "REQUEST.INVALID",
        ),
        ("GET", "/search?text=a", json!({}), 400, "REQUEST.INVALID"),
    ];
    for (method, path, body, status, code) in refused {
        let answer = api.send(method, path, body).await;
        assert_eq!(answer, (status, error_body(code)), "{method} {path}");
    }
}
