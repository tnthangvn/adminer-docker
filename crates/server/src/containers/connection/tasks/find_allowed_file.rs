use std::{fs, path::PathBuf};

use ig_core::ErrorCode;
use tokio::task::spawn_blocking;

pub async fn run(folders: Vec<PathBuf>, server: String) -> Result<String, ErrorCode> {
    spawn_blocking(move || find(&folders, &server))
        .await
        .map_err(|_| ErrorCode::Unexpected)?
        .ok_or(ErrorCode::FileNotAllowed)
}

fn find(folders: &[PathBuf], server: &str) -> Option<String> {
    let file = ig_drivers::locate_sqlite_file(server).ok()?;
    let file = fs::canonicalize(file).ok()?;
    let mut folders = folders.iter().filter_map(|f| fs::canonicalize(f).ok());
    let is_inside = folders.any(|folder| file.starts_with(folder));
    let file = is_inside.then_some(file)?;
    file.into_os_string().into_string().ok()
}
