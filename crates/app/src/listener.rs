use std::{
    error::Error,
    io::{self, ErrorKind},
    net::IpAddr,
    time::Duration,
};

use tokio::{net::TcpListener, time::sleep};

const DEFAULT_PORT: u16 = 7432;
const PAUSE: Duration = Duration::from_millis(100);

pub async fn bind_again(
    address: IpAddr,
    kept_port: Option<u16>,
    requested_port: Option<u16>,
) -> Result<TcpListener, Box<dyn Error>> {
    if let Some(port) = kept_port
        && let Ok(listener) = TcpListener::bind((address, port)).await
    {
        return Ok(listener);
    }
    bind(address, requested_port).await
}

pub fn share(listener: TcpListener) -> io::Result<(TcpListener, TcpListener)> {
    let listener = listener.into_std()?;
    let copy = TcpListener::from_std(listener.try_clone()?)?;
    Ok((TcpListener::from_std(listener)?, copy))
}

pub async fn refuse_connections(listener: &TcpListener) {
    loop {
        if listener.accept().await.is_err() {
            sleep(PAUSE).await;
        }
    }
}

pub async fn bind(
    address: IpAddr,
    requested_port: Option<u16>,
) -> Result<TcpListener, Box<dyn Error>> {
    match requested_port {
        Some(port) => TcpListener::bind((address, port))
            .await
            .map_err(|error| describe(address, port, &error).into()),
        None => bind_or_free_port(address, DEFAULT_PORT)
            .await
            .map_err(|error| describe(address, DEFAULT_PORT, &error).into()),
    }
}

async fn bind_or_free_port(address: IpAddr, port: u16) -> io::Result<TcpListener> {
    match TcpListener::bind((address, port)).await {
        Err(error) if error.kind() == ErrorKind::AddrInUse => TcpListener::bind((address, 0)).await,
        result => result,
    }
}

fn describe(address: IpAddr, port: u16, error: &io::Error) -> String {
    match error.kind() {
        ErrorKind::AddrInUse => {
            format!("port {port} is already in use, choose another one with --port")
        }
        ErrorKind::AddrNotAvailable => format!("this machine does not have the address {address}"),
        _ => format!("cannot listen on port {port}: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    const LOCALHOST: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

    async fn busy_port() -> (TcpListener, u16) {
        let busy = TcpListener::bind((LOCALHOST, 0)).await.unwrap();
        let port = busy.local_addr().unwrap().port();
        (busy, port)
    }

    #[tokio::test]
    async fn busy_default_port_falls_back_to_a_free_one() {
        let (_busy, port) = busy_port().await;

        let listener = bind_or_free_port(LOCALHOST, port).await.unwrap();

        assert_eq!(listener.local_addr().unwrap().ip(), LOCALHOST);
        assert_ne!(listener.local_addr().unwrap().port(), port);
    }

    #[tokio::test]
    async fn busy_requested_port_is_an_error() {
        let (_busy, port) = busy_port().await;

        let error = bind(LOCALHOST, Some(port)).await.unwrap_err();

        assert!(error.to_string().contains("already in use"));
    }

    #[tokio::test]
    async fn a_restart_keeps_its_port_when_it_is_still_free() {
        let (before, port) = busy_port().await;
        let (other, taken) = busy_port().await;
        drop(before);

        let kept = bind_again(LOCALHOST, Some(port), Some(0)).await.unwrap();
        assert_eq!(kept.local_addr().unwrap().port(), port);

        let moved = bind_again(LOCALHOST, Some(taken), Some(0)).await.unwrap();
        assert_ne!(moved.local_addr().unwrap().port(), taken);
        let requested = Some(other.local_addr().unwrap().port());
        assert!(bind_again(LOCALHOST, Some(taken), requested).await.is_err());
    }

    #[tokio::test]
    async fn a_shared_port_stays_taken_and_answers_nobody() {
        use tokio::{io::AsyncReadExt, net::TcpStream};

        let (listener, port) = busy_port().await;
        let (first, second) = share(listener).unwrap();
        drop(first);

        assert!(bind(LOCALHOST, Some(port)).await.is_err());
        let visit = async {
            let mut stream = TcpStream::connect((LOCALHOST, port)).await.unwrap();
            stream.read(&mut [0]).await.unwrap_or(0)
        };
        tokio::select! {
            () = refuse_connections(&second) => unreachable!(),
            received = visit => assert_eq!(received, 0),
        }
    }

    #[tokio::test]
    async fn an_address_of_another_machine_is_an_error() {
        let error = bind("192.0.2.1".parse().unwrap(), Some(0))
            .await
            .unwrap_err();

        assert!(error.to_string().contains("does not have the address"));
    }
}
