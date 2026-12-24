use ig_core::{AppError, ErrorCode};
use tokio::task::spawn_blocking;

use crate::containers::{
    connection::registry::Registry,
    ssh::{errors::app_error, routes::TrustHost},
};

pub async fn run(registry: &Registry, key: TrustHost) -> Result<(), AppError> {
    let tunnels = registry.tunnels();
    spawn_blocking(move || tunnels.trust_host(&key.host, key.port, &key.fingerprint))
        .await
        .map_err(|_| ErrorCode::Unexpected)?
        .map_err(app_error)
}
