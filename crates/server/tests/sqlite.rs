mod support;

use std::fs;

use axum::Router;
use serde_json::{Value, json};
use support::{Machine, call, error_body, json_body};

fn login(server: &str) -> Value {
    json!({ "system": "sqlite", "server": server, "username": "", "password": null })
}

async fn send(router: &Router, method: &str, path: &str, body: Value) -> (u16, Value) {
    let (status, answer) = call(router, method, path, &body.to_string()).await;
    let answer = match answer.as_str() {
        "" => Value::Null,
        answer => json_body(answer),
    };
    (status, answer)
}

async fn connect(router: &Router, body: Value) -> (u16, Value) {
    send(router, "POST", "/api/connections", body).await
}

#[tokio::test]
async fn opens_a_file_and_changes_it() {
    let machine = Machine::new();
    fs::write(machine.path("shop.db"), "").unwrap();
    let file = machine.path("shop.db");
    let file = file.to_str().unwrap();
    let router = machine.start();
    let (status, connection) = connect(&router, login(&format!(" {file} "))).await;
    assert_eq!(status, 201, "{connection}");
    assert_eq!(connection["server"], file);
    assert_eq!(connection["capabilities"]["schemas"], false);
    assert_eq!(connection["capabilities"]["alter"], true);
    let id = connection["id"].as_str().unwrap();
    let sizes = format!("/api/connections/{id}/database-sizes");
    let answer = send(&router, "GET", &sizes, Value::Null).await;
    assert_eq!(answer, (200, json!([])));
    let delete = format!("/api/connections/{id}/databases/delete");
    let body = json!({ "databases": ["main"], "closeConnections": true });
    let answer = send(&router, "POST", &delete, body).await;
    assert_eq!(answer, (422, error_body("CONNECTION.UNSUPPORTED")));
    assert!(machine.path("shop.db").exists());
    let schema = format!("/api/connections/{id}/databases/main/schemas/-");

    let column = |name: &str, type_name: &str, identity: bool| {
        json!({
            "originalName": null, "name": name, "type": type_name, "nullable": !identity,
            "default": { "kind": "none" }, "identity": identity, "comment": null,
        })
    };
    let change = json!({
        "table": null,
        "draft": {
            "name": "món/1",
            "comment": null,
            "columns": [column("id", "INTEGER", true), column("tên", "TEXT", false)],
            "indexes": [{
                "originalName": null, "name": null, "columns": ["id"],
                "unique": true, "primary": true,
            }],
            "foreignKeys": [],
        },
    });
    let path = format!("{schema}/tables");
    let (status, preview) = send(&router, "POST", &format!("{path}/preview"), change.clone()).await;
    assert_eq!(status, 200, "{preview}");
    let mut approved = change;
    approved["expectedStatements"] = preview["statements"].clone();
    let (status, applied) = send(&router, "POST", &format!("{path}/apply"), approved).await;
    assert_eq!(status, 200, "{applied}");

    let table = format!("{schema}/tables/m%C3%B3n%2F1");
    let row = json!({ "values": { "tên": { "kind": "value", "text": "Phở" } } });
    let (status, inserted) = send(&router, "POST", &format!("{table}/rows"), row).await;
    assert_eq!((status, inserted), (201, json!({ "key": { "id": "1" } })));
    let (status, tables) = send(&router, "GET", &format!("{schema}/tables"), Value::Null).await;
    assert_eq!(status, 200);
    assert_eq!(tables[0]["name"], "món/1");
    assert_eq!(tables[0]["rowEstimate"], 1);
}

#[tokio::test]
async fn refuses_what_is_not_a_database_file() {
    let machine = Machine::new();
    fs::write(machine.path("text.db"), "only text ".repeat(200)).unwrap();
    let router = machine.start();
    let place = |name: &str| machine.path(name).to_str().unwrap().to_owned();

    let mut with_ssh = login(&place("text.db"));
    with_ssh["ssh"] = json!({ "host": "bastion", "signIn": { "method": "config" } });
    for (body, status, code) in [
        (login(&place("none.db")), 404, "CONNECTION.FILE_NOT_FOUND"),
        (
            login(&place("text.db")),
            422,
            "CONNECTION.FILE_NOT_A_DATABASE",
        ),
        (login(" "), 400, "REQUEST.INVALID"),
        (with_ssh, 400, "REQUEST.INVALID"),
    ] {
        assert_eq!(connect(&router, body).await, (status, error_body(code)));
    }
    assert!(!machine.path("none.db").exists());
}

#[tokio::test]
async fn a_profile_never_asks_for_or_keeps_a_password() {
    let machine = Machine::new();
    fs::write(machine.path("shop.db"), "").unwrap();
    let file = machine.path("shop.db");
    let mut connection = login(file.to_str().unwrap());
    connection["username"] = json!("someone");
    connection["password"] = json!("unused-pass");
    connection["database"] = json!("other");
    let router = machine.start();
    let input = json!({ "name": "Shop", "savePasswords": false, "connection": connection });
    let (status, profile) = send(&router, "POST", "/api/profiles", input).await;
    assert_eq!(status, 201, "{profile}");
    assert!(!profile.to_string().contains("someone"));

    let router = machine.start();
    let path = format!("/api/profiles/{}/connect", profile["id"].as_str().unwrap());
    let (status, answer) = send(&router, "POST", &path, json!({})).await;

    assert_eq!(status, 201, "{answer}");
}

async fn open(machine: &Machine, router: &Router, name: &str) -> String {
    fs::write(machine.path(name), "").unwrap();
    let file = machine.path(name);
    let (status, connection) = connect(router, login(file.to_str().unwrap())).await;
    assert_eq!(status, 201, "{connection}");
    let id = connection["id"].as_str().unwrap();
    format!("/api/connections/{id}/databases/main")
}

fn query(sql: &str) -> Value {
    json!({
        "queryId": "one", "schema": "-", "sql": sql, "rowLimit": 10,
        "stopOnError": true, "transaction": false,
    })
}

#[tokio::test]
async fn moves_a_database_through_a_sql_file() {
    let machine = Machine::new();
    let router = machine.start();
    let source = open(&machine, &router, "source.db").await;
    let target = open(&machine, &router, "target.db").await;
    let setup = "CREATE TABLE t (id INTEGER PRIMARY KEY, done BOOLEAN);
        INSERT INTO t VALUES (1, 1), (2, 0); CREATE VIEW v AS SELECT id FROM t";
    let (status, answer) = send(&router, "POST", &format!("{source}/query"), query(setup)).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["results"][1]["affected"], 2);

    let export = json!({
        "scope": { "schema": "-", "everything": true },
        "format": "sql", "gzip": false, "dropExisting": false,
    });
    let path = format!("{source}/export");
    let filtered = json!({
        "scope": { "schema": "-", "tables": [{ "name": "t", "structure": true, "data": true }] },
        "format": "sql", "gzip": false, "dropExisting": true,
        "filters": [{ "column": "id", "op": "eq", "value": "1" }],
    });
    let (status, answer) = send(&router, "POST", &path, filtered).await;
    assert_eq!((status, answer), (400, error_body("REQUEST.INVALID")));
    let mut dump = export.clone();
    dump["format"] = "dump".into();
    let (status, answer) = send(&router, "POST", &path, dump).await;
    assert_eq!((status, answer), (400, error_body("REQUEST.INVALID")));
    let left_out = export["scope"].clone();
    let (status, _) = send(&router, "POST", &format!("{path}/left-out"), left_out).await;
    assert_eq!(status, 400);
    let (status, script) = call(&router, "POST", &path, &export.to_string()).await;
    assert_eq!(status, 200, "{script}");
    let path = format!("{target}/import?schema=-&stopOnError=true&transaction=true");
    let (status, report) = call(&router, "POST", &path, &script).await;
    let report = json_body(&report);
    assert_eq!((status, &report["failed"]), (200, &json!(0)), "{report}");

    let path = format!("{target}/schemas/-/tables/t/import?format=csv&header=true&mode=upsert");
    let (status, answer) = call(&router, "POST", &path, "id,done\n2,true\n3,0\n").await;
    assert_eq!((status, json_body(&answer)), (200, json!({ "rows": 2 })));
    let path = format!("{target}/query");
    let (_, answer) = send(
        &router,
        "POST",
        &path,
        query("SELECT done FROM t, v USING (id)"),
    )
    .await;
    let cell = |text: &str| json!([{ "text": text, "truncated": false }]);
    let rows = json!([cell("1"), cell("1"), cell("0")]);
    assert_eq!(answer["results"][0]["rows"], rows, "{answer}");
    assert_eq!(answer["openTransaction"], false);
}

#[tokio::test]
async fn cancels_and_explains_queries() {
    let machine = Machine::new();
    let router = machine.start();
    let path = open(&machine, &router, "shop.db").await;
    let endless = "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c)
        SELECT max(n) FROM c";
    let run_path = format!("{path}/query");
    let run = send(&router, "POST", &run_path, query(endless));
    let cancel = async {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        send(
            &router,
            "POST",
            &format!("{path}/query/one/cancel"),
            Value::Null,
        )
        .await
    };
    let (answer, cancelled) = tokio::join!(run, cancel);
    assert_eq!(answer, (409, error_body("QUERY.CANCELLED")));
    assert_eq!(cancelled.0, 204);

    let explain = json!({ "schema": "-", "sql": "SELECT 1", "analyze": true });
    let (status, answer) = send(&router, "POST", &format!("{path}/query/explain"), explain).await;
    assert_eq!(status, 200, "{answer}");
    assert!(answer["plan"].as_str().unwrap().contains("Rows: 1"));
}

#[tokio::test]
async fn has_no_other_databases_to_create_or_leave_unchosen() {
    let machine = Machine::new();
    let router = machine.start();
    let database = open(&machine, &router, "shop.db").await;
    let path = database.strip_suffix("/databases/main").unwrap();
    let (_, connection) = send(&router, "GET", path, Value::Null).await;
    assert_eq!(connection["capabilities"]["createDatabases"], false);
    assert_eq!(connection["capabilities"]["serverSql"], false);

    let unsupported = (422, error_body("CONNECTION.UNSUPPORTED"));
    let draft = json!({ "name": "other" });
    let preview = format!("{path}/databases/preview");
    assert_eq!(
        send(&router, "POST", &preview, draft).await,
        unsupported.clone()
    );
    let run = format!("{path}/query");
    assert_eq!(
        send(&router, "POST", &run, query("SELECT 1")).await,
        unsupported
    );
}
