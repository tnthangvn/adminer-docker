use std::collections::HashSet;

use ig_core::{
    AppError, DatabaseDeletion, DatabaseError, DatabaseResult, DatabaseResults, ErrorCode,
};

use crate::containers::connection::registry::Registry;

pub async fn run(
    registry: &Registry,
    id: &str,
    request: DatabaseDeletion,
) -> Result<DatabaseResults, AppError> {
    let driver = registry.sql(id)?;
    let names: HashSet<_> = request.databases.iter().collect();
    if names.is_empty() || names.len() < request.databases.len() {
        return Err(ErrorCode::RequestInvalid.into());
    }
    let work = async move {
        let mut results = Vec::with_capacity(request.databases.len());
        let mut unreachable: Option<DatabaseError> = None;
        for database in request.databases {
            let error = match unreachable.clone() {
                Some(error) => Some(error),
                None => driver
                    .delete_database(&database, request.close_connections)
                    .await
                    .err(),
            };
            match &error {
                Some(error) if error.code == ErrorCode::Unsupported => {
                    return Err(ErrorCode::Unsupported.into());
                }
                Some(error) if is_unreachable(error.code) => unreachable = Some(error.clone()),
                _ => {}
            }
            results.push(DatabaseResult { database, error });
        }
        Ok(DatabaseResults { results })
    };
    tokio::spawn(work)
        .await
        .map_err(|_| ErrorCode::Unexpected)?
}

fn is_unreachable(code: ErrorCode) -> bool {
    matches!(
        code,
        ErrorCode::Unreachable
            | ErrorCode::ConnectionLost
            | ErrorCode::TimedOut
            | ErrorCode::SshUnreachable
    )
}
