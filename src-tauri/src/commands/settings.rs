
use tauri::State;

use crate::ai::routing::RoutingConfig;
use crate::database::repositories::settings;
use crate::state::AppState;

#[tauri::command]
pub fn set_app_setting(
    key: String,
    value: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    if key == "ai.routing" {
        let config: RoutingConfig = serde_json::from_str(&value)
            .map_err(|error| format!("Invalid routing configuration: {error}"))?;

        config.validate()?;
    }

    settings::set(&state.database, &key, &value)
}

#[tauri::command]
pub fn get_app_setting(
    key: String,
    state: State<'_, AppState>,
) -> Result<Option<String>, String> {
    settings::get(&state.database, &key)
}
