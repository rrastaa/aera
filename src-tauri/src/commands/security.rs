
use tauri::command;

use crate::security;

#[command]
pub fn save_api_key(
    provider: String,
    api_key: String,
) -> Result<(), String> {
    security::save_api_key(&provider, &api_key)
}

#[command]
pub fn has_api_key(
    provider: String,
) -> Result<bool, String> {
    Ok(security::get_api_key(&provider)?.is_some())
}

#[command]
pub fn delete_api_key(
    provider: String,
) -> Result<(), String> {
    security::delete_api_key(&provider)
}
