use std::sync::Arc;

use ig_core::{AppError, System};
use ig_drivers::{Dialer, Login};

use super::{find_allowed_file, ssh_dialer::SshDialer};
use crate::containers::connection::{
    registry::{ActiveConnection, Registry},
    routes::Connection,
};

pub async fn run(
    registry: &Registry,
    id: String,
    profile_name: Option<String>,
    target: ig_store::Connection,
) -> Result<Connection, AppError> {
    let dialer = match &target.ssh {
        Some(ssh) => Some(Arc::new(SshDialer::new(registry.tunnels(), ssh)?) as Arc<dyn Dialer>),
        None => None,
    };
    let shown_file = (target.system == System::Sqlite).then(|| target.server.clone());
    let server = match registry.sqlite_folders() {
        Some(folders) if shown_file.is_some() => {
            find_allowed_file::run(folders.to_vec(), target.server).await?
        }
        _ => target.server,
    };
    let login = Login {
        server,
        username: target.username.clone(),
        password: target
            .password
            .map(|password| password.expose().to_owned())
            .unwrap_or_default(),
        database: target.database.clone(),
    };
    let session = ig_drivers::open_through(target.system, login, dialer).await?;
    let connection = Connection {
        profile_id: profile_name.is_some().then(|| id.clone()),
        id,
        name: profile_name,
        system: target.system,
        server: shown_file.unwrap_or(session.server),
        username: target.username,
        database: target.database,
        via: target.ssh.map(|ssh| ssh.host),
        capabilities: target.system.capabilities(),
    };
    registry.add(ActiveConnection {
        connection: connection.clone(),
        driver: session.driver,
    });
    Ok(connection)
}
