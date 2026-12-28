mod support;

use axum::Router;
use serde_json::{Value, json};
use support::{Machine, call, error_body, json_body, router, test_postgres_url};
use tokio_postgres::NoTls;

fn login(url: &str, database: Option<&str>) -> Value {
    let (credentials, address) = url
        .strip_prefix("postgres://")
        .and_then(|rest| rest.split_once('@'))
        .unwrap();
    let (username, password) = credentials.split_once(':').unwrap();
    json!({
        "system": "postgresql",
        "server": address.split('/').next().unwrap(),
        "username": username,
        "password": password,
        "database": database,
    })
}

#[tokio::test]
async fn opens_browses_and_closes_a_connection() {
    let Some(url) = test_postgres_url() else {
        return;
    };
    let router = router();
    let request = login(&url, Some("postgres"));

    let (status, answer) = call(&router, "POST", "/api/connections", &request.to_string()).await;
    assert_eq!(status, 201, "{answer}");
    let connection = json_body(&answer);
    let id = connection["id"].as_str().unwrap();
    assert_eq!(
        connection,
        json!({
            "id": id,
            "profileId": null,
            "name": null,
            "system": "postgresql",
            "server": request["server"],
            "username": request["username"],
            "database": "postgres",
            "via": null,
            "capabilities": {
                "sql": true,
                "schemas": true,
                "structure": true,
                "alter": true,
                "keys": false,
                "regex": true,
                "dropDatabases": true, "createDatabases": true, "serverSql": true,
                "dump": true,
            },
        })
    );

    let path = format!("/api/connections/{id}");
    let (status, answer) = call(&router, "GET", &path, "").await;
    assert_eq!((status, json_body(&answer)), (200, connection));

    let (status, answer) = call(&router, "GET", &format!("{path}/databases"), "").await;
    assert_eq!(status, 200);
    let databases = json_body(&answer);
    assert!(
        databases
            .as_array()
            .unwrap()
            .contains(&json!({ "name": "postgres", "isProtected": true }))
    );

    let (status, answer) = call(&router, "GET", &format!("{path}/database-sizes"), "").await;
    assert_eq!(status, 200);
    let sizes = json_body(&answer);
    let mut sizes = sizes.as_array().unwrap().iter();
    let size = sizes.find(|size| size["name"] == "postgres").unwrap();
    assert!(size["sizeBytes"].as_i64().unwrap() > 0);

    let schemas = format!("{path}/databases/postgres/schemas");
    let (status, answer) = call(&router, "GET", &schemas, "").await;
    assert_eq!(status, 200);
    assert_eq!(
        json_body(&answer),
        json!([{ "name": "public", "tableCount": 0, "isDefault": true }])
    );

    let tables = format!("{schemas}/public/tables");
    let (status, answer) = call(&router, "GET", &tables, "").await;
    assert_eq!((status, answer.as_str()), (200, "[]"));

    let (status, answer) = call(&router, "GET", &format!("{path}/redis"), "").await;
    assert_eq!(status, 422);
    assert_eq!(json_body(&answer), error_body("CONNECTION.UNSUPPORTED"));

    let missing = format!("{path}/databases/kh%C3%B4ng%20c%C3%B3%2F/schemas");
    let (status, answer) = call(&router, "GET", &missing, "").await;
    assert_eq!(status, 422);
    let error = &json_body(&answer)["error"];
    assert_eq!(error["code"], "CONNECTION.DATABASE_NOT_FOUND");
    assert!(error["message"].as_str().unwrap().contains("không có/"));

    let (status, answer) = call(&router, "DELETE", &path, "").await;
    assert_eq!((status, answer.as_str()), (204, ""));
    let (status, answer) = call(&router, "GET", &path, "").await;
    assert_eq!(status, 404);
    assert_eq!(json_body(&answer), error_body("CONNECTION.NOT_FOUND"));
}

#[tokio::test]
async fn deletes_databases_one_by_one_and_goes_on_after_a_failure() {
    let Some(url) = test_postgres_url() else {
        return;
    };
    let (admin, connection) = tokio_postgres::connect(&url, NoTls).await.unwrap();
    tokio::spawn(connection);
    for name in ["ig_test_api_1", "ig_test_api_2"] {
        let drop = format!("DROP DATABASE IF EXISTS {name}");
        admin.batch_execute(&drop).await.unwrap();
        let create = format!("CREATE DATABASE {name}");
        admin.batch_execute(&create).await.unwrap();
    }
    let router = router();
    let (_, opened) = send(&router, "POST", "/api/connections", &login(&url, None)).await;
    let id = opened["id"].as_str().unwrap();
    let path = format!("/api/connections/{id}/databases/delete");

    let nothing = json!({ "databases": [], "closeConnections": false });
    let answer = send(&router, "POST", &path, &nothing).await;
    assert_eq!(answer, (400, error_body("REQUEST.INVALID")));
    let chosen = [
        "ig_test_api_1",
        "postgres",
        "ig_test_api_no",
        "ig_test_api_2",
    ];
    let request = json!({ "databases": chosen, "closeConnections": false });
    let (status, answer) = send(&router, "POST", &path, &request).await;

    assert_eq!(status, 200, "{answer}");
    let refused = |code: &str| json!({ "code": code, "message": null, "connections": null });
    assert_eq!(
        answer["results"],
        json!([
            { "database": "ig_test_api_1", "error": null },
            { "database": "postgres", "error": refused("DATABASE.PROTECTED") },
            { "database": "ig_test_api_no", "error": refused("CONNECTION.DATABASE_NOT_FOUND") },
            { "database": "ig_test_api_2", "error": null },
        ])
    );
}

#[tokio::test]
async fn reports_a_failed_login_without_the_password() {
    let Some(url) = test_postgres_url() else {
        return;
    };
    let mut request = login(&url, None);
    request["password"] = "wrong-secret".into();

    let (status, answer) = call(&router(), "POST", "/api/connections", &request.to_string()).await;

    assert_eq!(status, 422);
    let error = &json_body(&answer)["error"];
    assert_eq!(error["code"], "CONNECTION.LOGIN_FAILED");
    assert!(error["message"].is_string());
    assert!(!answer.contains("wrong-secret"));
}

async fn send(router: &Router, method: &str, path: &str, body: &Value) -> (u16, Value) {
    let (status, answer) = call(router, method, path, &body.to_string()).await;
    let answer = if answer.is_empty() {
        Value::Null
    } else {
        json_body(&answer)
    };
    (status, answer)
}

fn profile(url: &str, saves_passwords: bool) -> Value {
    json!({
        "name": "Shop",
        "savePasswords": saves_passwords,
        "connection": login(url, Some("postgres")),
    })
}

#[tokio::test]
async fn a_profile_with_its_password_survives_a_restart() {
    let Some(url) = test_postgres_url() else {
        return;
    };
    let machine = Machine::new();
    let router = machine.start();
    let (_, saved) = send(&router, "POST", "/api/profiles", &profile(&url, true)).await;
    let id = saved["id"].as_str().unwrap();
    let (profile_path, path) = (
        format!("/api/profiles/{id}"),
        format!("/api/connections/{id}"),
    );
    let connect = format!("{profile_path}/connect");

    let (status, connection) = send(&router, "POST", &connect, &json!({})).await;
    assert_eq!(status, 201, "{connection}");
    assert_eq!(connection["id"], id);
    assert_eq!(connection["profileId"], id);
    assert_eq!(connection["name"], "Shop");
    let (_, listed) = send(&router, "GET", "/api/profiles", &Value::Null).await;
    assert_eq!(listed[0]["isOpen"], true);

    let router = machine.start();
    let (_, listed) = send(&router, "GET", "/api/profiles", &Value::Null).await;
    assert_eq!(listed[0]["isOpen"], false);
    let closing_a_lost_one = send(&router, "DELETE", &path, &Value::Null).await;
    assert_eq!(
        closing_a_lost_one,
        (404, error_body("CONNECTION.NOT_FOUND"))
    );
    let databases = format!("{path}/databases");
    let (status, answer) = send(&router, "GET", &databases, &Value::Null).await;
    assert_eq!(status, 200, "{answer}");
    let reopened = send(&router, "GET", &path, &Value::Null).await;
    assert_eq!(reopened, (200, connection));

    let (status, _) = send(&router, "DELETE", &profile_path, &Value::Null).await;
    assert_eq!(status, 204);
    let gone = send(&router, "GET", &databases, &Value::Null).await;
    assert_eq!(gone, (404, error_body("CONNECTION.NOT_FOUND")));
}

#[tokio::test]
async fn a_profile_without_its_password_asks_again_after_a_restart() {
    let Some(url) = test_postgres_url() else {
        return;
    };
    let machine = Machine::new();
    let router = machine.start();
    let (_, saved) = send(&router, "POST", "/api/profiles", &profile(&url, false)).await;
    let id = saved["id"].as_str().unwrap();
    let connect = format!("/api/profiles/{id}/connect");
    let databases = format!("/api/connections/{id}/databases");
    let password = json!({ "password": login(&url, None)["password"] });

    let refused = send(&router, "POST", &connect, &json!({})).await;
    assert_eq!(refused, (422, error_body("PROFILE.PASSWORD_REQUIRED")));
    let (status, _) = send(&router, "POST", &connect, &password).await;
    assert_eq!(status, 201);
    let (status, _) = send(&router, "GET", &databases, &Value::Null).await;
    assert_eq!(status, 200);

    let router = machine.start();
    let lost = send(&router, "GET", &databases, &Value::Null).await;
    assert_eq!(lost, (409, error_body("CONNECTION.PASSWORD_NEEDED")));
    let (status, _) = send(&router, "POST", &connect, &password).await;
    assert_eq!(status, 201);
    let (status, _) = send(&router, "GET", &databases, &Value::Null).await;
    assert_eq!(status, 200);
}

#[tokio::test]
async fn editing_a_profile_closes_the_connection_only_when_it_no_longer_fits() {
    let Some(url) = test_postgres_url() else {
        return;
    };
    let router = router();
    let (_, saved) = send(&router, "POST", "/api/profiles", &profile(&url, false)).await;
    let id = saved["id"].as_str().unwrap();
    let path = format!("/api/profiles/{id}");
    let password = json!({ "password": login(&url, None)["password"] });
    let connect = format!("{path}/connect");
    assert_eq!(send(&router, "POST", &connect, &password).await.0, 201);

    let mut change = profile(&url, true);
    change["name"] = "Renamed".into();
    let (_, updated) = send(&router, "PUT", &path, &change).await;
    assert_eq!(updated["isOpen"], true);
    let open = format!("/api/connections/{id}");
    let (_, connection) = send(&router, "GET", &open, &Value::Null).await;
    assert_eq!(connection["name"], "Renamed");
    change["savePasswords"] = false.into();
    let (_, updated) = send(&router, "PUT", &path, &change).await;
    assert_eq!(updated["isOpen"], true);

    change["connection"]["username"] = "someone_else".into();
    let (_, updated) = send(&router, "PUT", &path, &change).await;
    assert_eq!(updated["isOpen"], false);
}

#[tokio::test]
async fn a_connection_the_database_dropped_comes_back_by_itself() {
    let Some(url) = test_postgres_url() else {
        return;
    };
    let (admin, connection) = tokio_postgres::connect(&url, NoTls).await.unwrap();
    tokio::spawn(connection);
    let name = "ig_test_dropped";
    for statement in ["DROP DATABASE IF EXISTS", "CREATE DATABASE"] {
        let statement = format!("{statement} {name}");
        admin.batch_execute(&statement).await.unwrap();
    }
    let router = router();
    let request = login(&url, Some(name));
    let (_, connection) = send(&router, "POST", "/api/connections", &request).await;
    let id = connection["id"].as_str().unwrap();
    let dropped = admin
        .execute(
            "SELECT pg_terminate_backend(pid, 5000) FROM pg_stat_activity WHERE datname = $1",
            &[&name],
        )
        .await
        .unwrap();
    assert_eq!(dropped, 1);

    let databases = format!("/api/connections/{id}/databases");
    let (status, answer) = send(&router, "GET", &databases, &Value::Null).await;

    assert_eq!(status, 200, "{answer}");
    drop(router);
    let drop = format!("DROP DATABASE {name} WITH (FORCE)");
    admin.batch_execute(&drop).await.unwrap();
}

#[tokio::test]
async fn creates_a_database_and_runs_sql_without_choosing_one() {
    let Some(url) = test_postgres_url() else {
        return;
    };
    let (admin, connection) = tokio_postgres::connect(&url, NoTls).await.unwrap();
    tokio::spawn(connection);
    let clean = r#"DROP DATABASE IF EXISTS "Ig test/mới""#;
    admin.batch_execute(clean).await.unwrap();
    let router = router();
    let (_, opened) = send(&router, "POST", "/api/connections", &login(&url, None)).await;
    let path = format!("/api/connections/{}", opened["id"].as_str().unwrap());

    let (status, options) = send(
        &router,
        "GET",
        &format!("{path}/database-options"),
        &Value::Null,
    )
    .await;
    assert_eq!(status, 200, "{options}");
    assert_eq!(options["defaultTemplate"], "template1");

    let databases = format!("{path}/databases");
    let mut draft = json!({ "name": "Ig test/mới", "encoding": "SQL_ASCII", "collation": "C" });
    let (status, preview) = send(&router, "POST", &format!("{databases}/preview"), &draft).await;
    assert_eq!(status, 200, "{preview}");
    draft["expectedStatement"] = "CREATE DATABASE other".into();
    let answer = send(&router, "POST", &databases, &draft).await;
    assert_eq!(answer, (409, error_body("DATABASE.CHANGED")));
    draft["expectedStatement"] = preview["statement"].clone();
    let answer = send(&router, "POST", &databases, &draft).await;
    let made = json!({ "name": "Ig test/mới", "isProtected": false });
    assert_eq!(answer, (201, made.clone()));
    let (status, answer) = send(&router, "POST", &databases, &draft).await;
    assert_eq!(
        (status, &answer["error"]["code"]),
        (409, &json!("DATABASE.EXISTS"))
    );
    let (_, listed) = send(&router, "GET", &databases, &Value::Null).await;
    assert!(listed.as_array().unwrap().contains(&made));

    let place = send(&router, "GET", &format!("{path}/query/place"), &Value::Null).await;
    assert_eq!(place, (200, json!({ "database": "postgres" })));
    let query = json!({
        "queryId": "one", "sql": "SELECT current_database(); DROP DATABASE \"Ig test/mới\"",
        "rowLimit": 10, "stopOnError": true, "transaction": false,
    });
    let (status, answer) = send(&router, "POST", &format!("{path}/query"), &query).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["results"][0]["rows"][0][0]["text"], "postgres");
    assert_eq!(answer["results"][1]["error"], Value::Null);
    let (_, listed) = send(&router, "GET", &databases, &Value::Null).await;
    assert!(!listed.as_array().unwrap().contains(&made));
}
