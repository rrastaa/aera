use tauri::State;

use crate::ai::preferences::{self, UserPreferences};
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

    if key == preferences::USER_PREFERENCES_KEY {
        let _: UserPreferences = serde_json::from_str(&value)
            .map_err(|error| format!("Invalid user preferences: {error}"))?;
    }

    settings::set(&state.database, &key, &value)
}

#[tauri::command]
pub fn get_app_setting(key: String, state: State<'_, AppState>) -> Result<Option<String>, String> {
    settings::get(&state.database, &key)
}

#[tauri::command]
pub fn get_user_preferences(state: State<'_, AppState>) -> Result<UserPreferences, String> {
    preferences::load(&state.database)
}

#[tauri::command]
pub fn update_user_preferences(
    preferences: UserPreferences,
    state: State<'_, AppState>,
) -> Result<UserPreferences, String> {
    preferences::save(&state.database, &preferences)?;
    Ok(preferences)
}
