use ig_core::ErrorCode;
use ig_tunnel::SshHost;
use tokio::task::spawn_blocking;

use crate::containers::connection::registry::Registry;

pub async fn run(registry: &Registry) -> Result<Vec<SshHost>, ErrorCode> {
    let tunnels = registry.tunnels();
    spawn_blocking(move || tunnels.hosts())
        .await
        .map_err(|_| ErrorCode::Unexpected)
}
