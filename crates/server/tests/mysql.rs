mod support;

use std::env;

use serde_json::{Value, json};
use support::{call, error_body, json_body, router};

#[tokio::test]
async fn serves_a_mysql_database() {
    let Ok(address) = env::var("TEST_MYSQL_ADDRESS") else {
        println!("SKIPPED: TEST_MYSQL_ADDRESS is not set, run `make test-db`");
        return;
    };
    let router = router();
    let send = async |method: &str, path: &str, body: Value| {
        let (status, answer) = call(&router, method, path, &body.to_string()).await;
        let answer = if answer.is_empty() {
            Value::Null
        } else {
            json_body(&answer)
        };
        (status, answer)
    };
    let mut login = json!({
        "system": "mysql", "server": address, "username": "root", "password": "", "database": "sys",
    });
    let answer = send("POST", "/api/connections", login.clone()).await;
    assert_eq!(answer, (422, error_body("PROFILE.PASSWORD_REQUIRED")));
    login["password"] = env::var("TEST_MYSQL_PASSWORD").unwrap().into();

    let (status, connection) = send("POST", "/api/connections", login).await;

    assert_eq!(status, 201, "{connection}");
    let capabilities = json!({
        "sql": true, "schemas": false, "structure": true, "alter": true, "keys": false, "regex": true,
        "dropDatabases": true, "createDatabases": true, "serverSql": true, "dump": false,
    });
    assert_eq!(connection["system"], "mysql");
    assert_eq!(connection["capabilities"], capabilities);
    let id = connection["id"].as_str().unwrap();
    let database = format!("/api/connections/{id}/databases/sys");
    let schema = format!("{database}/schemas/-");
    let (_, schemas) = send("GET", &format!("{database}/schemas"), Value::Null).await;
    assert_eq!(schemas[0]["name"], "-");

    let column = |name: &str, type_name: &str, identity: bool| {
        json!({
            "originalName": null, "name": name, "type": type_name, "nullable": !identity,
            "default": { "kind": "none" }, "identity": identity, "comment": null,
        })
    };
    let mut change = json!({
        "table": null,
        "draft": {
            "name": "đơn/1", "comment": null, "foreignKeys": [],
            "columns": [column("id", "bigint unsigned", true), column("note", "varchar(20)", false)],
            "indexes": [{
                "originalName": null, "name": null, "columns": ["id"], "unique": true, "primary": true,
            }],
        },
    });
    let (status, preview) = send("POST", &format!("{schema}/tables/preview"), change.clone()).await;
    assert_eq!(status, 200, "{preview}");
    change["expectedStatements"] = preview["statements"].clone();
    let (status, applied) = send("POST", &format!("{schema}/tables/apply"), change).await;
    assert_eq!(
        (status, &applied["statements"]),
        (200, &preview["statements"])
    );

    let table = format!("{schema}/tables/%C4%91%C6%A1n%2F1");
    let new = json!({ "values": { "note": { "kind": "value", "text": "một" } } });
    let answer = send("POST", &format!("{table}/rows"), new).await;
    assert_eq!(answer, (201, json!({ "key": { "id": "1" } })));
    let edit = |original: &str| {
        json!({
            "keys": [{ "id": "1" }],
            "values": { "note": { "kind": "value", "text": "hai" } },
            "original": { "note": original },
        })
    };
    let answer = send("PATCH", &format!("{table}/rows"), edit("MỘT")).await;
    assert_eq!(answer, (409, error_body("ROW.CHANGED")));
    let answer = send("PATCH", &format!("{table}/rows"), edit("một")).await;
    assert_eq!(answer, (200, json!({ "affected": 1 })));
    let (status, structure) = send("GET", &format!("{table}/structure"), Value::Null).await;
    assert_eq!(status, 200);
    assert_eq!(structure["columns"][0]["identity"], "byDefault");

    let query = |sql: &str| {
        json!({
            "queryId": "one", "schema": "-", "sql": sql, "rowLimit": 1,
            "stopOnError": true, "transaction": false,
        })
    };
    let run = format!("{database}/query");
    let sql = "SELECT 18446744073709551615 AS n UNION SELECT 2; START TRANSACTION";
    let (status, answer) = send("POST", &run, query(sql)).await;
    assert_eq!((status, &answer["openTransaction"]), (200, &json!(true)));
    let first = &answer["results"][0];
    assert_eq!(first["rows"][0][0]["text"], "18446744073709551615");
    assert_eq!(first["truncated"], true);

    let mut wanted = json!({
        "scope": { "schema": "-", "tables": [{ "name": "đơn/1", "structure": true, "data": true }] },
        "format": "sql", "gzip": false, "dropExisting": true,
    });
    let path = format!("{database}/export");
    let (status, script) = call(&router, "POST", &path, &wanted.to_string()).await;
    assert_eq!(status, 200);
    let path = format!("{database}/import?schema=-&stopOnError=true&transaction=false");
    let (status, report) = call(&router, "POST", &path, &script).await;
    assert_eq!((status, &json_body(&report)["failed"]), (200, &json!(0)));
    let path = format!("{table}/import?format=csv&header=true&mode=upsert");
    let (status, answer) = call(&router, "POST", &path, "id,note\n1,ba\n2,bốn\n").await;
    assert_eq!((status, json_body(&answer)), (200, json!({ "rows": 2 })));
    wanted["format"] = "csv".into();
    let path = format!("{database}/export");
    let (status, csv) = call(&router, "POST", &path, &wanted.to_string()).await;
    assert_eq!((status, csv.as_str()), (200, "id,note\n1,ba\n2,bốn\n"));

    wanted["format"] = "dump".into();
    let answer = send("POST", &path, wanted.clone()).await;
    assert_eq!(answer, (400, error_body("REQUEST.INVALID")));

    let schemas = format!("{database}/schemas");
    let answer = send("POST", &schemas, json!({ "name": "x" })).await;
    assert_eq!(answer, (422, error_body("CONNECTION.UNSUPPORTED")));
    let action = json!({ "action": "drop", "tables": ["đơn/1"], "cascade": false });
    let (status, answer) = send("POST", &format!("{schema}/tables/actions"), action).await;
    assert_eq!(
        (status, &answer["results"][0]["error"]),
        (200, &Value::Null)
    );
    let answer = send("GET", &format!("{table}/structure"), Value::Null).await;
    assert_eq!(answer, (404, error_body("TABLE.NOT_FOUND")));

    let path = format!("/api/connections/{id}");
    let answer = send("GET", &format!("{path}/query/place"), Value::Null).await;
    assert_eq!(answer, (200, json!({ "database": null })));
    let mut script = query("DROP DATABASE IF EXISTS `ig api/new`; SELECT DATABASE()");
    script["schema"] = Value::Null;
    script["rowLimit"] = 10.into();
    let run = format!("{path}/query");
    let (status, answer) = send("POST", &run, script.clone()).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["results"][1]["rows"][0][0], Value::Null, "{answer}");

    let databases = format!("{path}/databases");
    let mut draft = json!({ "name": "ig api/new", "encoding": "latin1" });
    let (status, preview) = send("POST", &format!("{databases}/preview"), draft.clone()).await;
    assert_eq!(status, 200, "{preview}");
    draft["expectedStatement"] = preview["statement"].clone();
    let answer = send("POST", &databases, draft.clone()).await;
    let made = json!({ "name": "ig api/new", "isProtected": false });
    assert_eq!(answer, (201, made));
    let (status, answer) = send("POST", &databases, draft).await;
    assert_eq!(
        (status, &answer["error"]["code"]),
        (409, &json!("DATABASE.EXISTS"))
    );
    script["sql"] = "USE `ig api/new`; SELECT DATABASE(); DROP DATABASE `ig api/new`".into();
    let (_, answer) = send("POST", &run, script).await;
    assert_eq!(answer["results"][1]["rows"][0][0]["text"], "ig api/new");
    assert_eq!(answer["results"][2]["error"], Value::Null);
}
