use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const CREDENTIALS_FILE_NAME: &str = "credentials.json";
static STORE_LOCK: Mutex<()> = Mutex::new(());

fn validate_provider(provider: &str) -> Result<(), String> {
    let allowed_providers = ["tokenmurah", "openai", "gemini"];
    if !allowed_providers.contains(&provider) {
        return Err("Unsupported AI provider".to_string());
    }
    Ok(())
}

fn credentials_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join(CREDENTIALS_FILE_NAME)
}

fn read_store(path: &Path) -> Result<BTreeMap<String, String>, String> {
    if !path.exists() {
        return Ok(BTreeMap::new());
    }

    let raw = fs::read_to_string(path).map_err(|_| "Failed to read local credential store".to_string())?;
    if raw.trim().is_empty() {
        return Ok(BTreeMap::new());
    }

    serde_json::from_str::<BTreeMap<String, String>>(&raw)
        .map_err(|_| "Invalid local credential store format".to_string())
}

fn write_store(path: &Path, store: &BTreeMap<String, String>) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|_| "Failed to prepare credential directory".to_string())?;
    }

    let json = serde_json::to_string_pretty(store)
        .map_err(|_| "Failed to serialize local credentials".to_string())?;

    fs::write(path, json).map_err(|_| "Failed to write local credentials".to_string())?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let permissions = fs::Permissions::from_mode(0o600);
        let _ = fs::set_permissions(path, permissions);
    }

    Ok(())
}

/// Menyimpan API key ke file lokal `credentials.json` (izin 0600) tanpa menyentuh macOS Keychain.
pub fn save_api_key(app_data_dir: &Path, provider: &str, api_key: &str) -> Result<(), String> {
    validate_provider(provider)?;
    if api_key.trim().is_empty() {
        return Err("API key cannot be empty".to_string());
    }

    let _guard = STORE_LOCK
        .lock()
        .map_err(|_| "Credential store lock poisoned".to_string())?;
    let path = credentials_path(app_data_dir);
    let mut store = read_store(&path)?;
    store.insert(provider.to_string(), api_key.trim().to_string());
    write_store(&path, &store)
}

/// Membaca API key dari file lokal `credentials.json` tanpa memicu pop-up password perangkat.
pub fn get_api_key(app_data_dir: &Path, provider: &str) -> Result<Option<String>, String> {
    validate_provider(provider)?;

    let _guard = STORE_LOCK
        .lock()
        .map_err(|_| "Credential store lock poisoned".to_string())?;
    let path = credentials_path(app_data_dir);
    let store = read_store(&path)?;
    Ok(store
        .get(provider)
        .filter(|value| !value.trim().is_empty())
        .cloned())
}

/// Menghapus API key provider dari file lokal `credentials.json`.
pub fn delete_api_key(app_data_dir: &Path, provider: &str) -> Result<(), String> {
    validate_provider(provider)?;

    let _guard = STORE_LOCK
        .lock()
        .map_err(|_| "Credential store lock poisoned".to_string())?;
    let path = credentials_path(app_data_dir);
    if !path.exists() {
        return Ok(());
    }

    let mut store = read_store(&path)?;
    if store.remove(provider).is_some() {
        write_store(&path, &store)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn saves_reads_and_deletes_local_api_keys_without_keychain() {
        let dir = std::env::temp_dir().join(format!("aera_creds_{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();

        assert_eq!(get_api_key(&dir, "tokenmurah").unwrap(), None);

        save_api_key(&dir, "tokenmurah", "tm-secret-123").unwrap();
        assert_eq!(
            get_api_key(&dir, "tokenmurah").unwrap(),
            Some("tm-secret-123".to_string())
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(credentials_path(&dir))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }

        delete_api_key(&dir, "tokenmurah").unwrap();
        assert_eq!(get_api_key(&dir, "tokenmurah").unwrap(), None);

        let _ = fs::remove_dir_all(&dir);
    }
}
