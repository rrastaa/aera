
use serde::Serialize;
use tauri::State;

use crate::state::AppState;

#[derive(Serialize)]
pub struct DatabaseStatus {
    pub sqlite_version: String,
    pub migration_version: i64,
}

#[tauri::command]
pub fn get_database_status(
    state: State<'_, AppState>,
) -> Result<DatabaseStatus, String> {
    Ok(DatabaseStatus {
        sqlite_version: state.database.health_check()?,
        migration_version: state.database.migration_version()?,
    })
}
