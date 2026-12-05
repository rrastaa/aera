use std::path::PathBuf;
use std::time::Instant;

use crate::database::Database;

pub struct AppState {
    pub started_at: Instant,
    pub database: Database,
    pub app_data_dir: PathBuf,
}

impl AppState {
    pub fn new(database: Database, app_data_dir: PathBuf) -> Self {
        Self {
            started_at: Instant::now(),
            database,
            app_data_dir,
        }
    }

    pub fn uptime_seconds(&self) -> u64 {
        self.started_at.elapsed().as_secs()
    }
}
