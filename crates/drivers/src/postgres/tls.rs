use tokio_postgres_rustls::MakeRustlsConnect;

use crate::tls;

pub fn connector() -> MakeRustlsConnect {
    MakeRustlsConnect::new(tls::client_config())
}
