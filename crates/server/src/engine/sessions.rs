use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
    time::Duration,
};

use ring::digest;
use tokio::time::Instant;

const IDLE_LIMIT: Duration = Duration::from_secs(12 * 60 * 60);

type Key = Vec<u8>;

#[derive(Default)]
pub struct Sessions(Mutex<HashMap<Key, Instant>>);

impl Sessions {
    pub fn open(&self) -> Result<String, getrandom::Error> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes)?;
        let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        let now = Instant::now();
        let mut sessions = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        sessions.retain(|_, last_used| now < *last_used + IDLE_LIMIT);
        sessions.insert(key_of(&token), now);
        Ok(token)
    }

    pub fn use_token(&self, token: &str) -> bool {
        let key = key_of(token);
        let now = Instant::now();
        let mut sessions = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match sessions.get_mut(&key) {
            Some(last_used) if now < *last_used + IDLE_LIMIT => {
                *last_used = now;
                true
            }
            Some(_) => {
                sessions.remove(&key);
                false
            }
            None => false,
        }
    }

    pub fn close(&self, token: &str) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&key_of(token));
    }
}

fn key_of(token: &str) -> Key {
    digest::digest(&digest::SHA256, token.as_bytes())
        .as_ref()
        .to_vec()
}
