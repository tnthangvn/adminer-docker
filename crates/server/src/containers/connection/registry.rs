use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError, RwLock},
};

use ig_core::{AppError, ErrorCode, RedisDriver, SqlDriver};
use ig_drivers::Driver;
use ig_store::{Store, StoreError};
use ig_tunnel::{Local, Tunnels};
use tokio::{sync::OnceCell, task::spawn_blocking};

use super::routes::Connection;

type Attempt = Arc<OnceCell<Result<(), AppError>>>;

pub struct ActiveConnection {
    pub connection: Connection,
    pub driver: Driver,
}

#[derive(Clone)]
pub struct Registry(Arc<Shared>);

struct Shared {
    active: RwLock<HashMap<String, Arc<ActiveConnection>>>,
    attempts: Mutex<HashMap<String, Attempt>>,
    store: Store,
    tunnels: Arc<Tunnels>,
    sqlite_folders: Option<Vec<PathBuf>>,
}

impl Registry {
    pub fn new(store: Store, ssh: Local, sqlite_folders: Option<Vec<PathBuf>>) -> Self {
        Self(Arc::new(Shared {
            active: RwLock::default(),
            attempts: Mutex::default(),
            store,
            tunnels: Arc::new(Tunnels::new(ssh)),
            sqlite_folders,
        }))
    }

    pub fn sqlite_folders(&self) -> Option<&[PathBuf]> {
        self.0.sqlite_folders.as_deref()
    }

    pub fn add(&self, active: ActiveConnection) {
        self.0
            .active
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(active.connection.id.clone(), Arc::new(active));
    }

    pub fn find(&self, id: &str) -> Result<Arc<ActiveConnection>, ErrorCode> {
        self.0
            .active
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .cloned()
            .ok_or(ErrorCode::ConnectionNotFound)
    }

    pub fn sql(&self, id: &str) -> Result<Arc<dyn SqlDriver>, ErrorCode> {
        self.find(id)?.driver.sql()
    }

    pub fn redis(&self, id: &str) -> Result<Arc<dyn RedisDriver>, ErrorCode> {
        self.find(id)?.driver.redis()
    }

    pub fn is_open(&self, id: &str) -> bool {
        self.find(id).is_ok()
    }

    pub fn rename(&self, id: &str, name: &str) {
        if let Ok(active) = self.find(id) {
            let mut connection = active.connection.clone();
            connection.name = Some(name.to_owned());
            self.add(ActiveConnection {
                connection,
                driver: active.driver.clone(),
            });
        }
    }

    pub fn remove(&self, id: &str) -> Result<(), ErrorCode> {
        self.0
            .active
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id)
            .map(drop)
            .ok_or(ErrorCode::ConnectionNotFound)
    }

    pub async fn share_attempt(
        &self,
        id: &str,
        attempt: impl Future<Output = Result<(), AppError>>,
    ) -> Result<(), AppError> {
        let attempts = || {
            self.0
                .attempts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
        };
        let shared = attempts().entry(id.to_owned()).or_default().clone();
        shared
            .get_or_init(|| async {
                let result = attempt.await;
                attempts().remove(id);
                result
            })
            .await
            .clone()
    }

    pub async fn with_store<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Store) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, AppError> {
        let store = self.0.store.clone();
        spawn_blocking(move || work(&store))
            .await
            .map_err(|_| ErrorCode::Unexpected)?
            .map_err(|error| {
                match error {
                    StoreError::NotFound => ErrorCode::ProfileNotFound,
                    StoreError::Unreadable => ErrorCode::StoreUnreadable,
                    StoreError::Readable => ErrorCode::StoreReadable,
                    StoreError::Io(_) => ErrorCode::Unexpected,
                }
                .into()
            })
    }

    pub fn tunnels(&self) -> Arc<Tunnels> {
        self.0.tunnels.clone()
    }
}
