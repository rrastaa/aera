
use rusqlite::Connection;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;
use std::sync::MutexGuard;

use super::migrations::run_migrations;

pub struct Database {
    connection: Mutex<Connection>,
}

impl Database {
    pub fn new(path: &Path) -> Result<Self, rusqlite::Error> {
        let mut connection = Connection::open(path)?;

        connection.busy_timeout(Duration::from_secs(5))?;

        connection.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;
            PRAGMA synchronous = FULL;
            "
        )?;

        run_migrations(&mut connection)?;

        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    pub fn health_check(&self) -> Result<String, String> {
        let connection = self.connection
            .lock()
            .map_err(|e| e.to_string())?;

        let version: String = connection
            .query_row(
                "SELECT sqlite_version()",
                [],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;

        Ok(version)
    }

    pub fn migration_version(&self) -> Result<i64, String> {
        let connection = self.connection
            .lock()
            .map_err(|e| e.to_string())?;

        connection.query_row(
            "SELECT COALESCE(MAX(version), 0)
             FROM schema_migrations",
            [],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())
    }
    pub fn connection(
        &self,
    ) -> Result<MutexGuard<'_, Connection>, String> {
        self.connection
            .lock()
            .map_err(|error| error.to_string())
    }
}
