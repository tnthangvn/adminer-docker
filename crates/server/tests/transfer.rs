mod support;

use std::{
    io::{Cursor, Read, Write},
    time::Duration,
};

use axum::{
    Router,
    body::{Body, Bytes},
    http::{Request, Response},
};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use futures_util::stream;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use support::{HOST, TOKEN, call, error_body, json_body, router, test_postgres_url};
use tokio::time::{sleep, timeout};
use tokio_postgres::{Client, NoTls};
use tower::ServiceExt;
use zip::ZipArchive;

struct Api {
    router: Router,
    client: Client,
    path: String,
}

impl Api {
    async fn open(url: &str, database: &str, setup: &str) -> Self {
        let admin = connect(url).await;
        let drop = format!("DROP DATABASE IF EXISTS {database} WITH (FORCE)");
        admin.batch_execute(&drop).await.unwrap();
        let create = format!("CREATE DATABASE {database}");
        admin.batch_execute(&create).await.unwrap();
        let (server, _) = url.rsplit_once('/').unwrap();
        let client = connect(&format!("{server}/{database}")).await;
        client.batch_execute(setup).await.unwrap();

        let credentials = server.strip_prefix("postgres://").unwrap();
        let (credentials, address) = credentials.split_once('@').unwrap();
        let (username, password) = credentials.split_once(':').unwrap();
        let login = json!({
            "system": "postgresql",
            "server": address,
            "username": username,
            "password": password,
            "database": "postgres",
        });
        let router = router();
        let (_, answer) = call(&router, "POST", "/api/connections", &login.to_string()).await;
        let connection = json_body(&answer);
        let id = connection["id"].as_str().unwrap();
        Self {
            path: format!("/api/connections/{id}/databases/{database}"),
            router,
            client,
        }
    }

    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        let path = format!("{}{path}", self.path);
        let (status, answer) = call(&self.router, "POST", &path, &body.to_string()).await;
        let answer = if answer.is_empty() {
            Value::Null
        } else {
            json_body(&answer)
        };
        (status, answer)
    }

    async fn send(&self, path: &str, body: impl Into<Body>) -> Response<Body> {
        let request = Request::post(format!("{}{path}", self.path))
            .header("host", HOST)
            .header("authorization", format!("Bearer {TOKEN}"))
            .header("content-type", "application/json")
            .body(body.into())
            .unwrap();
        self.router.clone().oneshot(request).await.unwrap()
    }

    async fn upload(&self, path: &str, body: impl Into<Body>) -> (u16, Value) {
        let response = self.send(path, body).await;
        let status = response.status().as_u16();
        (status, json_body(&support::text(response).await))
    }

    async fn download(&self, body: Value) -> (String, String, Vec<u8>) {
        let response = self.send("/export", body.to_string()).await;
        assert_eq!(response.status(), 200);
        let header = |name| response.headers()[name].to_str().unwrap().to_owned();
        let (content_type, name) = (header("content-type"), header("content-disposition"));
        let content = response.into_body().collect().await.unwrap().to_bytes();
        (content_type, name, content.to_vec())
    }

    async fn count(&self, sql: &str) -> i64 {
        self.client.query_one(sql, &[]).await.unwrap().get(0)
    }

    async fn assert_nothing_runs(&self) {
        let running = "SELECT count(*) FROM pg_stat_activity
            WHERE datname = current_database() AND pid <> pg_backend_pid()
            AND state <> 'idle' AND query LIKE '%nap%'";
        for _ in 0..50 {
            if self.count(running).await == 0 {
                return;
            }
            sleep(Duration::from_millis(100)).await;
        }
        panic!("the query still runs");
    }
}

async fn connect(url: &str) -> Client {
    let (client, connection) = tokio_postgres::connect(url, NoTls).await.unwrap();
    tokio::spawn(connection);
    client
}

fn export(tables: &[&str], format: &str, gzip: bool) -> Value {
    let table = |name: &&str| json!({ "name": name, "structure": true, "data": true });
    json!({
        "scope": { "schema": "public", "tables": tables.iter().map(table).collect::<Vec<_>>() },
        "format": format, "gzip": gzip, "dropExisting": false,
    })
}

fn gzip(content: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(content).unwrap();
    encoder.finish().unwrap()
}

fn gunzip(content: &[u8]) -> String {
    let mut text = String::new();
    GzDecoder::new(content).read_to_string(&mut text).unwrap();
    text
}

fn query(id: &str, sql: &str) -> Value {
    json!({
        "queryId": id, "schema": "public", "sql": sql, "rowLimit": 2,
        "stopOnError": true, "transaction": false,
    })
}

#[tokio::test]
async fn runs_explains_and_cancels_queries() {
    let Some(url) = test_postgres_url() else {
        return;
    };
    let api = Api::open(&url, "ig_server_query", "").await;

    let sql = "CREATE TABLE t (id bigint);\nINSERT INTO t VALUES (1), (2), (9007199254740993);\n\
        SELECT * FROM t; SELECT nope";
    let (status, answer) = api.post("/query", query("a", sql)).await;
    assert_eq!(status, 200);
    let results = answer["results"].as_array().unwrap();
    assert_eq!(results.len(), 4);
    assert_eq!(results[1]["affected"], 3);
    assert_eq!(results[2]["rows"].as_array().unwrap().len(), 2);
    assert_eq!(results[2]["truncated"], true);
    assert_eq!(results[3]["error"]["position"], 8);
    assert_eq!(answer["openTransaction"], false);

    let explain = json!({ "schema": "public", "sql": "SELECT * FROM t", "analyze": false });
    let (status, answer) = api.post("/query/explain", explain).await;
    assert_eq!(status, 200);
    assert!(answer["plan"].as_str().unwrap().contains("Seq Scan on"));

    let mut unlimited = query("a", "SELECT 1");
    unlimited["rowLimit"] = json!(10_001);
    let (status, answer) = api.post("/query", unlimited).await;
    assert_eq!((status, answer), (400, error_body("REQUEST.INVALID")));

    let nap = "SELECT pg_sleep(60) AS nap";
    let cancel = async {
        sleep(Duration::from_millis(500)).await;
        api.post("/query/b/cancel", Value::Null).await
    };
    let ((status, answer), cancelled) = tokio::join!(api.post("/query", query("b", nap)), cancel);
    assert_eq!(cancelled, (204, Value::Null));
    assert_eq!(
        (status, &answer["error"]["code"]),
        (409, &json!("QUERY.CANCELLED"))
    );
    api.assert_nothing_runs().await;

    let closed = api.post("/query", query("c", nap));
    timeout(Duration::from_millis(500), closed)
        .await
        .unwrap_err();
    api.assert_nothing_runs().await;
    let (status, _) = api.post("/query/unknown/cancel", Value::Null).await;
    assert_eq!(status, 204);
}

#[tokio::test]
async fn downloads_files() {
    let Some(url) = test_postgres_url() else {
        return;
    };
    let setup = r#"CREATE TABLE "đơn/1" (id int, note text); INSERT INTO "đơn/1" VALUES (1, 'một');
        CREATE TABLE two (id int); INSERT INTO two VALUES (2);
        CREATE VIEW slow AS SELECT pg_sleep(60)::text AS nap;
        CREATE VIEW broken AS
            SELECT repeat('x', 100) AS x, 1 / (9000 - n) AS y FROM generate_series(1, 9000) n"#;
    let api = Api::open(&url, "ig_server_export", setup).await;

    let (content_type, name, content) = api.download(export(&["đơn/1"], "csv", false)).await;
    assert_eq!(content_type, "text/csv; charset=utf-8");
    assert_eq!(
        name,
        "attachment; filename=\"__n_1.csv\"; filename*=UTF-8''%C4%91%C6%A1n_1.csv"
    );
    assert_eq!(content, "id,note\n1,một\n".as_bytes());

    let (content_type, name, script) = api.download(export(&["đơn/1", "two"], "sql", true)).await;
    assert_eq!(content_type, "application/gzip");
    assert!(name.contains("filename=\"public.sql.gz\""), "{name}");
    assert!(gunzip(&script).contains("\n1\tmột\n"));

    let (content_type, name, content) = api.download(export(&["đơn/1", "two"], "json", true)).await;
    assert_eq!(content_type, "application/zip");
    assert!(name.contains("filename=\"public.zip\""), "{name}");
    let mut archive = ZipArchive::new(Cursor::new(content)).unwrap();
    let names = archive.file_names().map(|name| name.unwrap().into_owned());
    let names: Vec<_> = names.collect();
    assert_eq!(names, ["đơn_1.json", "two.json"]);
    let mut text = String::new();
    let mut file = archive.by_name("two.json").unwrap();
    file.read_to_string(&mut text).unwrap();
    assert_eq!(json_body(&text), json!([{ "id": 2 }]));

    let mut everything = export(&[], "csv", false);
    everything["scope"] = json!({ "schema": "public", "everything": true });
    let (_, name, content) = api.download(everything.clone()).await;
    assert!(name.contains("filename=\"public.zip\""), "{name}");
    let archive = ZipArchive::new(Cursor::new(content)).unwrap();
    assert_eq!(archive.len(), 2);
    everything["format"] = json!("sql");
    let (_, name, script_of_all) = api.download(everything).await;
    assert!(name.contains("filename=\"public.sql\""), "{name}");
    let script_of_all = String::from_utf8(script_of_all).unwrap();
    assert!(script_of_all.starts_with("-- Not exported: owners"));
    assert!(script_of_all.contains("CREATE VIEW public.slow"));

    let response = api
        .send("/export", export(&["missing"], "sql", false).to_string())
        .await;
    assert_eq!(response.status(), 404);
    let (status, answer) = api.post("/export", export(&[], "sql", false)).await;
    assert_eq!((status, answer), (400, error_body("REQUEST.INVALID")));

    let response = api
        .send("/export", export(&["broken"], "csv", false).to_string())
        .await;
    assert_eq!(response.status(), 200);
    assert!(response.into_body().collect().await.is_err());

    let slow = api.send("/export", export(&["slow"], "csv", false).to_string());
    timeout(Duration::from_millis(500), slow).await.unwrap_err();
    api.assert_nothing_runs().await;

    let cleared = "DROP TABLE \"đơn/1\", two";
    api.client.batch_execute(cleared).await.unwrap();
    let path = "/import?schema=public&stopOnError=true&transaction=true";
    let (status, report) = api.upload(path, script).await;
    assert_eq!((status, &report["failed"]), (200, &json!(0)), "{report}");
    assert_eq!(api.count("SELECT count(*) FROM \"đơn/1\"").await, 1);
}

#[tokio::test]
async fn reads_uploads() {
    let Some(url) = test_postgres_url() else {
        return;
    };
    let setup = "CREATE TABLE t (id int PRIMARY KEY, note text)";
    let api = Api::open(&url, "ig_server_import", setup).await;
    let path = "/import?schema=public&stopOnError=false&transaction=false";

    let (status, mut report) = api
        .upload(path, "SELECT 1;\nSELECT x;\nINSERT INTO t VALUES (1)")
        .await;
    assert_eq!(status, 200);
    assert!(report["elapsedMs"].take().is_u64());
    assert_eq!(
        report,
        json!({
            "statements": 3, "failed": 1, "elapsedMs": null,
            "errors": [{
                "statement": 2, "line": 2, "message": "column \"x\" does not exist",
            }],
        })
    );

    let script = format!(
        "INSERT INTO t VALUES (2, '{}');\n",
        "0123456789".repeat(20_000)
    );
    let script = format!("{script}DELETE FROM t WHERE id = 2;\n").repeat(50);
    let mut packed = gzip(script.as_bytes());
    packed.extend(gzip(b"INSERT INTO t VALUES (3);"));
    let bytes = packed.iter().map(|byte| Bytes::copy_from_slice(&[*byte]));
    let chunks: Vec<_> = bytes.map(Ok::<_, std::io::Error>).collect();
    let (status, report) = api
        .upload(path, Body::from_stream(stream::iter(chunks)))
        .await;
    assert_eq!((status, &report["statements"]), (200, &json!(101)));
    assert_eq!(report["failed"], 0, "{report}");

    let mut damaged = packed.clone();
    damaged[200] ^= 0xff;
    for content in [&packed[..packed.len() / 2], &damaged] {
        let (status, answer) = api.upload(path, content.to_vec()).await;
        assert_eq!(
            (status, &answer["error"]["code"]),
            (422, &json!("IMPORT.UNREADABLE")),
            "{answer}"
        );
    }

    let table = "/schemas/public/tables/t/import?format=csv&header=true";
    let csv = gzip(b"id,note\n1,a\n7,b\n");
    let (status, answer) = api
        .upload(&format!("{table}&mode=upsert"), csv.clone())
        .await;
    assert_eq!((status, answer), (200, json!({ "rows": 2 })));
    let (status, answer) = api.upload(&format!("{table}&mode=insert"), csv).await;
    assert_eq!(status, 422, "{answer}");
    let (status, _) = api
        .upload("/schemas/public/tables/t/import?format=x", "")
        .await;
    assert_eq!(status, 400);
}

#[tokio::test]
async fn restores_a_dump() {
    let Some(url) = test_postgres_url() else {
        return;
    };
    let api = Api::open(&url, "ig_server_archive", "SELECT 1").await;
    let dump = include_bytes!("../../drivers/tests/support/archives/16-zstd.dump");
    let packed = gzip(dump);
    for (content, is_complete) in [
        (dump.to_vec(), true),
        (packed.clone(), true),
        (dump[..9000].to_vec(), false),
        (packed[..3000].to_vec(), false),
    ] {
        let (status, answer) = api.upload("/archive", content).await;
        let archive = &answer["archive"];
        assert_eq!((status, &archive["database"]), (200, &json!("Cửa hàng")));
        assert_eq!(archive["complete"], is_complete, "{answer}");
    }
    let (status, answer) = api.upload("/archive", "SELECT 1").await;
    assert_eq!((status, answer), (200, json!({ "archive": null })));
    let mut other_version = dump.to_vec();
    other_version[6] = 99;
    let (status, answer) = api.upload("/archive", other_version).await;
    assert_eq!(status, 422);
    assert_eq!(answer["error"]["code"], "IMPORT.ARCHIVE_VERSION");

    let path = "/import?schema=public&stopOnError=true&transaction=true";
    let (status, report) = api.upload(path, packed).await;
    assert_eq!((status, &report["failed"]), (200, &json!(0)), "{report}");
    assert_eq!(report["archive"]["contents"]["tables"], 11);
    assert_eq!(report["archive"]["committed"], true);
    assert_eq!(report["archive"]["notes"][0]["kind"], "privileges");
    let (_, report) = api.upload(path, dump.to_vec()).await;
    assert_eq!(report["failed"], 1);
    assert_eq!(report["archive"]["committed"], false);
    assert!(report["errors"][0]["object"].is_string(), "{report}");
    let replace = format!("{path}&replace=true");
    let (_, report) = api.upload(&replace, dump.to_vec()).await;
    assert_eq!(report["failed"], 0, "{report}");
    assert_eq!(api.count("SELECT count(*) FROM parts.big").await, 300);
}

#[tokio::test]
async fn exports_a_dump() {
    let Some(url) = test_postgres_url() else {
        return;
    };
    let setup = "CREATE TABLE t (id int PRIMARY KEY); INSERT INTO t VALUES (1), (2);
        CREATE FOREIGN DATA WRAPPER far; SELECT lo_create(7)";
    let api = Api::open(&url, "ig_server_dump", setup).await;
    let whole = json!({ "schema": "public", "wholeDatabase": true });
    let request = |scope: &Value, format: &str| json!({ "scope": scope, "format": format, "gzip": true, "dropExisting": false });
    let (kind, name, content) = api.download(request(&whole, "dump")).await;
    assert_eq!(kind, "application/octet-stream");
    assert!(name.contains("filename=\"ig_server_dump.dump\""), "{name}");
    assert!(content.starts_with(b"PGDMP"));
    let table = json!({ "schema": "public", "tables": [
        { "name": "t", "structure": true, "data": true },
    ] });
    let (_, name, _) = api.download(request(&table, "dump")).await;
    assert!(name.contains("filename=\"t.dump\""), "{name}");
    let (status, answer) = api.post("/export", request(&whole, "sql")).await;
    assert_eq!((status, answer), (400, error_body("REQUEST.INVALID")));

    let (status, answer) = api.post("/export/left-out", whole).await;
    let expected = json!({ "objects": ["foreign-data wrapper far"], "largeObjects": 0 });
    assert_eq!((status, answer), (200, expected));
    let (_, answer) = api.post("/export/left-out", table).await;
    assert_eq!(answer, json!({ "objects": [], "largeObjects": 1 }));
    let (status, _) = api
        .post("/export/left-out", json!({ "schema": "public" }))
        .await;
    assert_eq!(status, 400);

    let path = "/import?schema=public&stopOnError=true&transaction=true&replace=true";
    let (status, report) = api.upload(path, content).await;
    assert_eq!((status, &report["failed"]), (200, &json!(0)), "{report}");
    assert_eq!(api.count("SELECT count(*) FROM t").await, 2);
}
