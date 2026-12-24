use ig_core::{ErrorCode, System};
use ig_drivers::Login;
use tokio::net::TcpListener;

async fn error_code(port: u16) -> ErrorCode {
    let login = Login {
        server: format!("127.0.0.1:{port}"),
        username: "user".to_owned(),
        password: "secret".to_owned(),
        database: None,
    };
    ig_drivers::open(System::Postgresql, login)
        .await
        .err()
        .unwrap()
        .code
}

#[tokio::test]
async fn reports_a_closed_port() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    assert_eq!(error_code(port).await, ErrorCode::Unreachable);
}

#[tokio::test(start_paused = true)]
async fn gives_up_on_a_server_that_never_answers() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();

    assert_eq!(error_code(port).await, ErrorCode::TimedOut);
}
