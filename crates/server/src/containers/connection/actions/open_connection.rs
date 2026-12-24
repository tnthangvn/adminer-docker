use ig_core::{AppError, ErrorCode};
use ig_drivers::Login;

use crate::containers::connection::{
    registry::{ActiveConnection, Registry},
    routes::{Connection, OpenConnection},
};

pub async fn run(registry: &Registry, request: OpenConnection) -> Result<Connection, AppError> {
    let database = request.database.filter(|name| !name.is_empty());
    let login = Login {
        server: request.server,
        username: request.username.clone(),
        password: request.password,
        database: database.clone(),
    };
    let session = ig_drivers::open(request.system, login).await?;
    let connection = Connection {
        id: random_id()?,
        system: request.system,
        server: session.server,
        username: request.username,
        database,
    };
    registry.add(ActiveConnection {
        connection: connection.clone(),
        driver: session.driver,
    });
    Ok(connection)
}

fn random_id() -> Result<String, AppError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| ErrorCode::Unexpected)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
