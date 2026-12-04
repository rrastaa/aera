
use keyring::Entry;

const SERVICE_NAME: &str = "com.aera.desktop.api-keys";

fn create_entry(provider: &str) -> Result<Entry, String> {
    let allowed_providers = ["tokenmurah", "openai", "gemini"];

    if !allowed_providers.contains(&provider) {
        return Err("Unsupported AI provider".to_string());
    }

    Entry::new(SERVICE_NAME, provider)
        .map_err(|_| "Failed to access secure storage".to_string())
}

pub fn save_api_key(
    provider: &str,
    api_key: &str,
) -> Result<(), String> {
    if api_key.trim().is_empty() {
        return Err("API key cannot be empty".to_string());
    }

    let entry = create_entry(provider)?;

    entry
        .set_password(api_key)
        .map_err(|_| "Failed to save API key".to_string())
}

pub fn get_api_key(
    provider: &str,
) -> Result<Option<String>, String> {
    let entry = create_entry(provider)?;

    match entry.get_password() {
        Ok(api_key) => Ok(Some(api_key)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err("Failed to retrieve API key".to_string()),
    }
}

pub fn delete_api_key(
    provider: &str,
) -> Result<(), String> {
    let entry = create_entry(provider)?;

    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err("Failed to delete API key".to_string()),
    }
}
