use crate::database::Database;
use rusqlite::{OptionalExtension, params};

pub fn set(database: &Database, key: &str, value: &str) -> Result<(), String> {
    let connection = database.connection()?;

    connection
        .execute(
            "INSERT INTO app_settings (key, value)
         VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET
            value = excluded.value,
            updated_at = CURRENT_TIMESTAMP",
            params![key, value],
        )
        .map_err(|error| error.to_string())?;

    Ok(())
}

pub fn get(database: &Database, key: &str) -> Result<Option<String>, String> {
    let connection = database.connection()?;

    connection
        .query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            [key],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())
}
