use std::{
    collections::HashMap,
    sync::{Arc, PoisonError, RwLock},
};

use ig_core::{ErrorCode, SqlDriver};

use super::routes::Connection;

pub struct ActiveConnection {
    pub connection: Connection,
    pub driver: Arc<dyn SqlDriver>,
}

#[derive(Clone, Default)]
pub struct Registry(Arc<RwLock<HashMap<String, Arc<ActiveConnection>>>>);

impl Registry {
    pub fn add(&self, active: ActiveConnection) {
        self.0
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(active.connection.id.clone(), Arc::new(active));
    }

    pub fn find(&self, id: &str) -> Result<Arc<ActiveConnection>, ErrorCode> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .cloned()
            .ok_or(ErrorCode::ConnectionNotFound)
    }

    pub fn remove(&self, id: &str) -> Result<(), ErrorCode> {
        self.0
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id)
            .map(drop)
            .ok_or(ErrorCode::ConnectionNotFound)
    }
}
