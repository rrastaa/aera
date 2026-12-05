use tauri::{State, command};

use crate::database::repositories::settings;
use crate::security;
use crate::state::AppState;

fn has_key_setting_key(provider: &str) -> Result<String, String> {
    let allowed = ["tokenmurah", "openai", "gemini"];
    if !allowed.contains(&provider) {
        return Err("Unsupported AI provider".to_string());
    }
    Ok(format!("security.has_key.{provider}"))
}

#[command]
pub fn save_api_key(
    provider: String,
    api_key: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let setting_key = has_key_setting_key(&provider)?;
    security::save_api_key(&provider, &api_key)?;
    // Simpan penanda non-rahasia di SQLite agar startup tidak memicu pop-up Keychain
    settings::set(&state.database, &setting_key, "true")
}

#[command]
pub fn has_api_key(provider: String, state: State<'_, AppState>) -> Result<bool, String> {
    let setting_key = has_key_setting_key(&provider)?;
    Ok(settings::get(&state.database, &setting_key)?.as_deref() == Some("true"))
}

#[command]
pub fn delete_api_key(provider: String, state: State<'_, AppState>) -> Result<(), String> {
    let setting_key = has_key_setting_key(&provider)?;
    security::delete_api_key(&provider)?;
    settings::set(&state.database, &setting_key, "false")
}
