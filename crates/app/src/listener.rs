use std::{
    error::Error,
    io::{self, ErrorKind},
    net::Ipv4Addr,
};

use tokio::net::TcpListener;

const DEFAULT_PORT: u16 = 7432;

pub async fn bind(requested_port: Option<u16>) -> Result<TcpListener, Box<dyn Error>> {
    match requested_port {
        Some(port) => bind_local(port)
            .await
            .map_err(|error| describe(port, &error).into()),
        None => Ok(bind_or_free_port(DEFAULT_PORT).await?),
    }
}

async fn bind_or_free_port(port: u16) -> io::Result<TcpListener> {
    match bind_local(port).await {
        Err(error) if error.kind() == ErrorKind::AddrInUse => bind_local(0).await,
        result => result,
    }
}

async fn bind_local(port: u16) -> io::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await
}

fn describe(port: u16, error: &io::Error) -> String {
    if error.kind() == ErrorKind::AddrInUse {
        format!("port {port} is already in use, choose another one with --port")
    } else {
        format!("cannot listen on port {port}: {error}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn listens_on_loopback_only() {
        let listener = bind_local(0).await.unwrap();

        assert_eq!(listener.local_addr().unwrap().ip(), Ipv4Addr::LOCALHOST);
    }

    #[tokio::test]
    async fn busy_default_port_falls_back_to_a_free_one() {
        let busy = bind_local(0).await.unwrap();
        let busy_port = busy.local_addr().unwrap().port();

        let listener = bind_or_free_port(busy_port).await.unwrap();

        assert_ne!(listener.local_addr().unwrap().port(), busy_port);
    }

    #[tokio::test]
    async fn busy_requested_port_is_an_error() {
        let busy = bind_local(0).await.unwrap();
        let busy_port = busy.local_addr().unwrap().port();

        let error = bind(Some(busy_port)).await.unwrap_err();

        assert!(error.to_string().contains("already in use"));
    }
}
