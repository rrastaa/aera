
use std::time::Instant;

use crate::database::Database;

pub struct AppState {
    pub started_at: Instant,
    pub database: Database,
}

impl AppState {
    pub fn new(database: Database) -> Self {
        Self {
            started_at: Instant::now(),
            database,
        }
    }

    pub fn uptime_seconds(&self) -> u64 {
        self.started_at.elapsed().as_secs()
    }
}
