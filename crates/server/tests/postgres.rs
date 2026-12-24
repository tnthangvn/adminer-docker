mod support;

use serde_json::{Value, json};
use support::{call, error_body, json_body, router, test_postgres_url};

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
            "system": "postgresql",
            "server": request["server"],
            "username": request["username"],
            "database": "postgres",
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
            .contains(&json!({ "name": "postgres" }))
    );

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
