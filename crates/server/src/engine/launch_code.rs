use std::{
    sync::{Mutex, PoisonError},
    time::Duration,
};

use subtle::ConstantTimeEq;
use tokio::time::Instant;

const LIFETIME: Duration = Duration::from_secs(60);

pub struct LaunchCode(Mutex<Option<(String, Instant)>>);

impl LaunchCode {
    pub fn new(code: String) -> Self {
        Self(Mutex::new(Some((code, Instant::now() + LIFETIME))))
    }

    pub(crate) fn redeem(&self, candidate: &str) -> bool {
        let mut current = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if current
            .as_ref()
            .is_some_and(|(_, expires)| Instant::now() >= *expires)
        {
            *current = None;
        }
        current
            .take_if(|(code, _)| code.as_bytes().ct_eq(candidate.as_bytes()).into())
            .is_some()
    }
}
