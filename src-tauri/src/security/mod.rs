pub mod conversation_crypto;

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use ring::hkdf::{HKDF_SHA256, KeyType, Salt};
use ring::rand::{SecureRandom, SystemRandom};
use serde::Serialize;

use crate::ai::providers::{SUPPORTED_PROVIDERS, is_supported_provider};

const VAULT_DIR_NAME: &str = "vault";
const VAULT_FILE_NAME: &str = "credentials.vault";
const KEY_FILE_NAME: &str = ".vault.key";
const LEGACY_PLAIN_FILE_NAME: &str = "credentials.json";
const VAULT_MAGIC_V1: &[u8; 4] = b"AEV1";
const VAULT_MAGIC_V2: &[u8; 4] = b"AEV2";
const HKDF_INFO_V2: &[u8] = b"aera.credential.vault.v2.chacha20poly1305";
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;

struct VaultKeyType;
impl KeyType for VaultKeyType {
    fn len(&self) -> usize {
        KEY_LEN
    }
}

/// Status aman yang boleh dikirim ke frontend (tanpa pernah menyertakan API key asli).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProviderCredentialStatus {
    pub provider: String,
    pub configured: bool,
    pub verified: Option<bool>,
}

/// Informasi jujur tentang backend penyimpanan kredensial aktif (tanpa rahasia).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CredentialStorageSecurityInfo {
    pub backend: String,
    pub native_keychain_active: bool,
    pub encryption: String,
    pub security_note: String,
}

pub fn credential_storage_security_info() -> CredentialStorageSecurityInfo {
    CredentialStorageSecurityInfo {
        backend: "encrypted_local_vault".to_string(),
        native_keychain_active: false,
        encryption: "ChaCha20-Poly1305 + HKDF-SHA256 (0600 atomic files)".to_string(),
        security_note: "API keys are encrypted in Aera's local vault (0600 file / 0700 directory permissions). Because unsigned macOS builds trigger repeated Keychain password prompts across rebuilds, native macOS Keychain ACL isolation is disabled; local 0600 permissions protect against other OS users but are not equivalent to macOS Keychain hardware/ACL isolation for processes under the same user account.".to_string(),
    }
}

/// Kontrak terpadu manajemen kredensial provider & varian agar dapat diuji dengan mock tanpa akses disk/OS.
pub trait CredentialStore: Send + Sync {
    // Legacy provider-level credential access (dipertahankan untuk migrasi aman & kompatibilitas mundur)
    fn save(&self, provider: &str, api_key: &str) -> Result<(), String>;
    fn get(&self, provider: &str) -> Result<Option<String>, String>;
    fn delete(&self, provider: &str) -> Result<(), String>;

    fn has(&self, provider: &str) -> Result<bool, String> {
        Ok(self.get(provider)?.is_some())
    }

    // Variant-level credential access (identitas kredensial terisolasi per variant UUID)
    fn save_variant(&self, variant_id: &str, api_key: &str) -> Result<(), String>;
    fn get_variant(&self, variant_id: &str) -> Result<Option<String>, String>;
    fn delete_variant(&self, variant_id: &str) -> Result<(), String>;

    fn has_variant(&self, variant_id: &str) -> Result<bool, String> {
        Ok(self.get_variant(variant_id)?.is_some())
    }

    // Namespaced external secrets (OAuth tokens, client secrets) — never stored in SQLite
    fn save_secret(&self, secret_ref: &str, secret_value: &str) -> Result<(), String>;
    fn get_secret(&self, secret_ref: &str) -> Result<Option<String>, String>;
    fn delete_secret(&self, secret_ref: &str) -> Result<(), String>;

    #[allow(dead_code)]
    fn has_secret(&self, secret_ref: &str) -> Result<bool, String> {
        Ok(self.get_secret(secret_ref)?.is_some())
    }
}

pub fn validate_provider_id(provider: &str) -> Result<(), String> {
    if !is_supported_provider(provider) {
        return Err(format!("Unsupported AI provider: {provider}"));
    }
    Ok(())
}

pub fn validate_variant_id(variant_id: &str) -> Result<String, String> {
    let trimmed = variant_id.trim();
    if trimmed.is_empty() {
        return Err("Variant ID cannot be empty.".to_string());
    }
    if trimmed.len() > 128 || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Invalid variant ID format.".to_string());
    }
    Ok(trimmed.to_string())
}

fn variant_vault_key(variant_id: &str) -> Result<String, String> {
    let clean = validate_variant_id(variant_id)?;
    Ok(format!("variant:{clean}"))
}

fn secret_vault_key(secret_ref: &str) -> Result<String, String> {
    let trimmed = secret_ref.trim();
    if trimmed.is_empty() || trimmed.len() > 160 {
        return Err("Invalid secret reference.".to_string());
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Secret reference contains invalid characters.".to_string());
    }
    Ok(format!("secret:{trimmed}"))
}

/// Penyimpanan kredensial terenkripsi AEAD (ChaCha20-Poly1305 + HKDF-SHA256).
///
/// AUDIT KEAMANAN:
/// - Menulis file kunci & vault secara atomik dengan mode Unix `0600` (direktori `0700`) via temp-file + rename
///   untuk menghilangkan jendela race-condition izin `0644` sebelum `chmod`.
/// - TIDAK menyimpan API key di SQLite atau file teks biasa.
/// - Catatan kejujuran: apabila `.vault.key` disimpan secara lokal bersama ciphertext pada sistem file pengguna,
///   perlindungan ini mengamankan data dari pengguna OS lain, namun TIDAK setara dengan isolasi ACL/Secure Enclave
///   macOS Keychain terhadap proses berbahaya pada akun pengguna (UID) yang sama.
pub struct EncryptedVaultStore {
    app_data_dir: PathBuf,
    lock: Mutex<()>,
    rng: SystemRandom,
}

impl fmt::Debug for EncryptedVaultStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncryptedVaultStore")
            .field("app_data_dir", &self.app_data_dir)
            .field("keys", &"[REDACTED]")
            .finish()
    }
}

impl EncryptedVaultStore {
    pub fn new(app_data_dir: impl Into<PathBuf>) -> Self {
        Self {
            app_data_dir: app_data_dir.into(),
            lock: Mutex::new(()),
            rng: SystemRandom::new(),
        }
    }

    fn isolated_vault_dir(&self) -> PathBuf {
        self.app_data_dir.join(VAULT_DIR_NAME)
    }

    fn v2_vault_path(&self) -> PathBuf {
        self.isolated_vault_dir().join(VAULT_FILE_NAME)
    }

    fn v2_key_path(&self) -> PathBuf {
        self.isolated_vault_dir().join(KEY_FILE_NAME)
    }

    fn v1_vault_path(&self) -> PathBuf {
        self.app_data_dir.join(VAULT_FILE_NAME)
    }

    fn v1_key_path(&self) -> PathBuf {
        self.app_data_dir.join(KEY_FILE_NAME)
    }

    fn legacy_plain_path(&self) -> PathBuf {
        self.app_data_dir.join(LEGACY_PLAIN_FILE_NAME)
    }

    fn ensure_secure_dir(path: &Path) -> Result<(), String> {
        fs::create_dir_all(path)
            .map_err(|_| "Failed to prepare secure credential directory".to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
        }
        Ok(())
    }

    fn set_owner_only_permissions(path: &Path) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        }
        #[cfg(not(unix))]
        {
            let _ = path;
        }
    }

    /// Menulis file secara atomik dengan izin awal `0600` sebelum terlihat di path tujuan.
    fn write_secret_file_atomic(target: &Path, bytes: &[u8]) -> Result<(), String> {
        if let Some(parent) = target.parent() {
            Self::ensure_secure_dir(parent)?;
        }

        let tmp_name = format!(
            ".{}.tmp.{}",
            target
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("vault"),
            uuid::Uuid::new_v4()
        );
        let tmp_path = target.with_file_name(tmp_name);

        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }

        let mut file = opts
            .open(&tmp_path)
            .map_err(|_| "Failed to create temporary credential file".to_string())?;

        if file.write_all(bytes).is_err() || file.sync_all().is_err() {
            let _ = fs::remove_file(&tmp_path);
            return Err("Failed to flush credential vault to disk".to_string());
        }
        drop(file);

        Self::set_owner_only_permissions(&tmp_path);
        fs::rename(&tmp_path, target).map_err(|_| {
            let _ = fs::remove_file(&tmp_path);
            "Failed to commit encrypted credential file".to_string()
        })?;
        Self::set_owner_only_permissions(target);
        Ok(())
    }

    fn load_key_file(path: &Path) -> Result<Option<[u8; KEY_LEN]>, String> {
        if !path.exists() {
            return Ok(None);
        }
        Self::set_owner_only_permissions(path);
        let bytes = fs::read(path).map_err(|_| "Failed to read credential key".to_string())?;
        if bytes.len() == KEY_LEN {
            let mut key = [0u8; KEY_LEN];
            key.copy_from_slice(&bytes);
            Ok(Some(key))
        } else {
            Err("Invalid credential master key length".to_string())
        }
    }

    fn load_or_create_master_key(&self) -> Result<[u8; KEY_LEN], String> {
        if let Some(key) = Self::load_key_file(&self.v2_key_path())? {
            return Ok(key);
        }

        // Jika terdapat kunci v1 sebelumnya, promosikan secara aman ke direktori vault v2
        if let Some(v1_key) = Self::load_key_file(&self.v1_key_path())? {
            Self::write_secret_file_atomic(&self.v2_key_path(), &v1_key)?;
            return Ok(v1_key);
        }

        let mut key = [0u8; KEY_LEN];
        self.rng
            .fill(&mut key)
            .map_err(|_| "Failed to generate secure vault key".to_string())?;
        Self::write_secret_file_atomic(&self.v2_key_path(), &key)?;
        Ok(key)
    }

    fn cipher_key_v1(&self, raw_key: &[u8; KEY_LEN]) -> Result<LessSafeKey, String> {
        let unbound = UnboundKey::new(&CHACHA20_POLY1305, raw_key)
            .map_err(|_| "Failed to initialize vault cipher".to_string())?;
        Ok(LessSafeKey::new(unbound))
    }

    fn cipher_key_v2(&self, raw_key: &[u8; KEY_LEN]) -> Result<LessSafeKey, String> {
        let salt = Salt::new(HKDF_SHA256, VAULT_MAGIC_V2);
        let prk = salt.extract(raw_key);
        let okm = prk
            .expand(&[HKDF_INFO_V2], VaultKeyType)
            .map_err(|_| "Failed to derive credential encryption subkey".to_string())?;
        let mut derived = [0u8; KEY_LEN];
        okm.fill(&mut derived)
            .map_err(|_| "Failed to expand credential subkey".to_string())?;
        let unbound = UnboundKey::new(&CHACHA20_POLY1305, &derived)
            .map_err(|_| "Failed to initialize derived vault cipher".to_string())?;
        Ok(LessSafeKey::new(unbound))
    }

    fn decrypt_vault_bytes(
        &self,
        raw: &[u8],
        master_key: &[u8; KEY_LEN],
    ) -> Result<BTreeMap<String, String>, String> {
        if raw.len() < 4 + NONCE_LEN {
            return Err("Corrupted encrypted credential vault".to_string());
        }

        let magic = &raw[..4];
        let mut nonce_bytes = [0u8; NONCE_LEN];
        nonce_bytes.copy_from_slice(&raw[4..4 + NONCE_LEN]);
        let mut buffer = raw[4 + NONCE_LEN..].to_vec();

        let key = if magic == VAULT_MAGIC_V2 {
            self.cipher_key_v2(master_key)?
        } else if magic == VAULT_MAGIC_V1 {
            self.cipher_key_v1(master_key)?
        } else {
            return Err("Unrecognized credential vault format".to_string());
        };

        let plaintext = key
            .open_in_place(
                Nonce::assume_unique_for_key(nonce_bytes),
                Aad::from(magic),
                &mut buffer,
            )
            .map_err(|_| "Credential vault authentication failed".to_string())?;

        serde_json::from_slice::<BTreeMap<String, String>>(plaintext)
            .map_err(|_| "Corrupted credential vault payload".to_string())
    }

    fn read_decrypted_map(&self) -> Result<BTreeMap<String, String>, String> {
        let mut map = BTreeMap::new();
        let v2_vault = self.v2_vault_path();
        let v1_vault = self.v1_vault_path();

        if v2_vault.exists() {
            Self::set_owner_only_permissions(&v2_vault);
            let master_key = self.load_or_create_master_key()?;
            let raw = fs::read(&v2_vault)
                .map_err(|_| "Failed to read encrypted credential vault".to_string())?;
            map = self.decrypt_vault_bytes(&raw, &master_key)?;
        } else if v1_vault.exists() {
            // Baca vault v1 lama, promosikan ke v2 secara terverifikasi sebelum menghapus v1
            let master_key = Self::load_key_file(&self.v1_key_path())?
                .or(Self::load_key_file(&self.v2_key_path())?)
                .ok_or_else(|| "Credential master key is missing".to_string())?;
            let raw = fs::read(&v1_vault)
                .map_err(|_| "Failed to read legacy encrypted credential vault".to_string())?;
            map = self.decrypt_vault_bytes(&raw, &master_key)?;
            Self::write_secret_file_atomic(&self.v2_key_path(), &master_key)?;
            self.write_encrypted_map(&map)?;

            // Verifikasi baca ulang v2 sebelum menghapus berkas v1
            let verify_raw = fs::read(&v2_vault)
                .map_err(|_| "Failed to verify upgraded credential vault".to_string())?;
            let verified = self.decrypt_vault_bytes(&verify_raw, &master_key)?;
            if verified == map {
                let _ = fs::remove_file(&v1_vault);
                let _ = fs::remove_file(self.v1_key_path());
            }
        }

        // Migrasi satu kali dari file plain-text terlama (jika masih ada) dengan verifikasi terlebih dahulu
        let legacy_path = self.legacy_plain_path();
        if legacy_path.exists() {
            if let Ok(legacy_raw) = fs::read_to_string(&legacy_path) {
                if let Ok(legacy_map) =
                    serde_json::from_str::<BTreeMap<String, String>>(&legacy_raw)
                {
                    let mut migrated = false;
                    for (provider, value) in legacy_map {
                        if is_supported_provider(&provider)
                            && !value.trim().is_empty()
                            && !map.contains_key(&provider)
                        {
                            map.insert(provider, value.trim().to_string());
                            migrated = true;
                        }
                    }
                    if migrated {
                        self.write_encrypted_map(&map)?;
                        let master_key = self.load_or_create_master_key()?;
                        let verify_raw = fs::read(&v2_vault).map_err(|_| {
                            "Failed to verify migrated credential vault".to_string()
                        })?;
                        let verified = self.decrypt_vault_bytes(&verify_raw, &master_key)?;
                        if verified == map {
                            let _ = fs::remove_file(&legacy_path);
                        }
                    } else {
                        let _ = fs::remove_file(&legacy_path);
                    }
                }
            }
        }

        Ok(map)
    }

    fn write_encrypted_map(&self, map: &BTreeMap<String, String>) -> Result<(), String> {
        let master_key = self.load_or_create_master_key()?;
        let cipher = self.cipher_key_v2(&master_key)?;

        let mut nonce_bytes = [0u8; NONCE_LEN];
        self.rng
            .fill(&mut nonce_bytes)
            .map_err(|_| "Failed to generate vault nonce".to_string())?;

        let mut in_out = serde_json::to_vec(map)
            .map_err(|_| "Failed to encode credentials for encryption".to_string())?;

        cipher
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce_bytes),
                Aad::from(VAULT_MAGIC_V2),
                &mut in_out,
            )
            .map_err(|_| "Failed to encrypt credential vault".to_string())?;

        let mut payload = Vec::with_capacity(VAULT_MAGIC_V2.len() + NONCE_LEN + in_out.len());
        payload.extend_from_slice(VAULT_MAGIC_V2);
        payload.extend_from_slice(&nonce_bytes);
        payload.extend_from_slice(&in_out);

        Self::write_secret_file_atomic(&self.v2_vault_path(), &payload)
    }

    fn save_internal(&self, entry_key: &str, api_key: &str) -> Result<(), String> {
        let trimmed = api_key.trim();
        if trimmed.is_empty() {
            return Err("API key cannot be empty.".to_string());
        }

        let _guard = self
            .lock
            .lock()
            .map_err(|_| "Credential vault lock poisoned".to_string())?;
        let mut map = self.read_decrypted_map()?;
        map.insert(entry_key.to_string(), trimmed.to_string());
        self.write_encrypted_map(&map)
    }

    fn get_internal(&self, entry_key: &str) -> Result<Option<String>, String> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| "Credential vault lock poisoned".to_string())?;
        let map = self.read_decrypted_map()?;
        Ok(map.get(entry_key).filter(|v| !v.trim().is_empty()).cloned())
    }

    fn delete_internal(&self, entry_key: &str) -> Result<(), String> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| "Credential vault lock poisoned".to_string())?;
        let mut map = self.read_decrypted_map()?;
        if map.remove(entry_key).is_some() {
            self.write_encrypted_map(&map)?;
        }
        Ok(())
    }
}

impl CredentialStore for EncryptedVaultStore {
    fn save(&self, provider: &str, api_key: &str) -> Result<(), String> {
        validate_provider_id(provider)?;
        self.save_internal(provider, api_key)
    }

    fn get(&self, provider: &str) -> Result<Option<String>, String> {
        validate_provider_id(provider)?;
        self.get_internal(provider)
    }

    fn delete(&self, provider: &str) -> Result<(), String> {
        validate_provider_id(provider)?;
        self.delete_internal(provider)
    }

    fn save_variant(&self, variant_id: &str, api_key: &str) -> Result<(), String> {
        let key = variant_vault_key(variant_id)?;
        self.save_internal(&key, api_key)
    }

    fn get_variant(&self, variant_id: &str) -> Result<Option<String>, String> {
        let key = variant_vault_key(variant_id)?;
        self.get_internal(&key)
    }

    fn delete_variant(&self, variant_id: &str) -> Result<(), String> {
        let key = variant_vault_key(variant_id)?;
        self.delete_internal(&key)
    }

    fn save_secret(&self, secret_ref: &str, secret_value: &str) -> Result<(), String> {
        let key = secret_vault_key(secret_ref)?;
        self.save_internal(&key, secret_value)
    }

    fn get_secret(&self, secret_ref: &str) -> Result<Option<String>, String> {
        let key = secret_vault_key(secret_ref)?;
        self.get_internal(&key)
    }

    fn delete_secret(&self, secret_ref: &str) -> Result<(), String> {
        let key = secret_vault_key(secret_ref)?;
        self.delete_internal(&key)
    }
}

/// Implementasi in-memory murni untuk unit test & integration test tanpa menyentuh filesystem/OS.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Default)]
pub struct InMemoryCredentialStore {
    items: Mutex<HashMap<String, String>>,
}

impl fmt::Debug for InMemoryCredentialStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InMemoryCredentialStore")
            .field("providers_configured", &"[REDACTED]")
            .finish()
    }
}

#[cfg_attr(not(test), allow(dead_code))]
impl InMemoryCredentialStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn save_key(&self, entry_key: &str, api_key: &str) -> Result<(), String> {
        let trimmed = api_key.trim();
        if trimmed.is_empty() {
            return Err("API key cannot be empty.".to_string());
        }

        let mut guard = self
            .items
            .lock()
            .map_err(|_| "Mock credential store lock poisoned".to_string())?;
        guard.insert(entry_key.to_string(), trimmed.to_string());
        Ok(())
    }

    fn get_key(&self, entry_key: &str) -> Result<Option<String>, String> {
        let guard = self
            .items
            .lock()
            .map_err(|_| "Mock credential store lock poisoned".to_string())?;
        Ok(guard.get(entry_key).cloned())
    }

    fn delete_key(&self, entry_key: &str) -> Result<(), String> {
        let mut guard = self
            .items
            .lock()
            .map_err(|_| "Mock credential store lock poisoned".to_string())?;
        guard.remove(entry_key);
        Ok(())
    }
}

impl CredentialStore for InMemoryCredentialStore {
    fn save(&self, provider: &str, api_key: &str) -> Result<(), String> {
        validate_provider_id(provider)?;
        self.save_key(provider, api_key)
    }

    fn get(&self, provider: &str) -> Result<Option<String>, String> {
        validate_provider_id(provider)?;
        self.get_key(provider)
    }

    fn delete(&self, provider: &str) -> Result<(), String> {
        validate_provider_id(provider)?;
        self.delete_key(provider)
    }

    fn save_variant(&self, variant_id: &str, api_key: &str) -> Result<(), String> {
        let key = variant_vault_key(variant_id)?;
        self.save_key(&key, api_key)
    }

    fn get_variant(&self, variant_id: &str) -> Result<Option<String>, String> {
        let key = variant_vault_key(variant_id)?;
        self.get_key(&key)
    }

    fn delete_variant(&self, variant_id: &str) -> Result<(), String> {
        let key = variant_vault_key(variant_id)?;
        self.delete_key(&key)
    }

    fn save_secret(&self, secret_ref: &str, secret_value: &str) -> Result<(), String> {
        let key = secret_vault_key(secret_ref)?;
        self.save_key(&key, secret_value)
    }

    fn get_secret(&self, secret_ref: &str) -> Result<Option<String>, String> {
        let key = secret_vault_key(secret_ref)?;
        self.get_key(&key)
    }

    fn delete_secret(&self, secret_ref: &str) -> Result<(), String> {
        let key = secret_vault_key(secret_ref)?;
        self.delete_key(&key)
    }
}

#[allow(dead_code)]
pub fn save_api_key(app_data_dir: &Path, provider: &str, api_key: &str) -> Result<(), String> {
    EncryptedVaultStore::new(app_data_dir).save(provider, api_key)
}

#[allow(dead_code)]
pub fn get_api_key(app_data_dir: &Path, provider: &str) -> Result<Option<String>, String> {
    EncryptedVaultStore::new(app_data_dir).get(provider)
}

#[allow(dead_code)]
pub fn delete_api_key(app_data_dir: &Path, provider: &str) -> Result<(), String> {
    EncryptedVaultStore::new(app_data_dir).delete(provider)
}

#[allow(dead_code)]
pub fn list_credential_statuses(
    store: &dyn CredentialStore,
    verified_lookup: impl Fn(&str) -> Option<bool>,
) -> Result<Vec<ProviderCredentialStatus>, String> {
    let mut statuses = Vec::with_capacity(SUPPORTED_PROVIDERS.len());
    for provider in SUPPORTED_PROVIDERS {
        let configured = store.has(provider)?;
        let verified = if configured {
            verified_lookup(provider)
        } else {
            None
        };
        statuses.push(ProviderCredentialStatus {
            provider: provider.to_string(),
            configured,
            verified,
        });
    }
    Ok(statuses)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn mock_credential_store_isolates_provider_and_variant_credentials() {
        let store = InMemoryCredentialStore::new();

        assert!(!store.has("openai").unwrap());
        assert!(store.save("claude", "sk-nope").is_err());
        assert!(store.save("openai", "   ").is_err());
        assert!(store.save_variant("", "sk-nope").is_err());
        assert!(store.save_variant("bad id", "sk-nope").is_err());

        store.save("tokenmurah", "tm-key-1").unwrap();
        store.save("openai", "sk-openai-1").unwrap();
        store.save("gemini", "gem-key-1").unwrap();

        // Two variants on same provider stay completely isolated
        let v1 = Uuid::new_v4().to_string();
        let v2 = Uuid::new_v4().to_string();
        store.save_variant(&v1, "sk-variant-one").unwrap();
        store.save_variant(&v2, "sk-variant-two").unwrap();

        assert_eq!(
            store.get_variant(&v1).unwrap().as_deref(),
            Some("sk-variant-one")
        );
        assert_eq!(
            store.get_variant(&v2).unwrap().as_deref(),
            Some("sk-variant-two")
        );

        // Replace credential
        store.save_variant(&v1, "sk-variant-one-rotated").unwrap();
        assert_eq!(
            store.get_variant(&v1).unwrap().as_deref(),
            Some("sk-variant-one-rotated")
        );
        assert_eq!(
            store.get_variant(&v2).unwrap().as_deref(),
            Some("sk-variant-two")
        );

        // Delete one variant leaves others untouched
        store.delete_variant(&v1).unwrap();
        assert!(!store.has_variant(&v1).unwrap());
        assert_eq!(
            store.get_variant(&v2).unwrap().as_deref(),
            Some("sk-variant-two")
        );
    }

    #[test]
    fn encrypted_vault_upgrades_v1_migrates_legacy_plain_and_enforces_permissions() {
        let dir = std::env::temp_dir().join(format!("aera_vault_{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();

        // Simulate legacy plain file migration
        let legacy_file = dir.join(LEGACY_PLAIN_FILE_NAME);
        fs::write(&legacy_file, r#"{"tokenmurah":"legacy-secret-xyz"}"#).unwrap();

        let vault = EncryptedVaultStore::new(&dir);
        assert_eq!(
            vault.get("tokenmurah").unwrap(),
            Some("legacy-secret-xyz".to_string())
        );
        // Legacy plain file must be deleted after verified migration
        assert!(!legacy_file.exists());

        let variant_id = Uuid::new_v4().to_string();
        vault
            .save_variant(&variant_id, "AIzaSuperSecretVariantCheck")
            .unwrap();
        let raw_vault_bytes = fs::read(vault.v2_vault_path()).unwrap();
        let raw_as_lossy = String::from_utf8_lossy(&raw_vault_bytes);
        assert_eq!(&raw_vault_bytes[..4], VAULT_MAGIC_V2);
        // Ciphertext on disk must NOT contain plaintext API key
        assert!(!raw_as_lossy.contains("AIzaSuperSecretVariantCheck"));
        assert!(!raw_as_lossy.contains("legacy-secret-xyz"));

        assert_eq!(
            vault.get_variant(&variant_id).unwrap(),
            Some("AIzaSuperSecretVariantCheck".to_string())
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let vault_dir_mode = fs::metadata(vault.isolated_vault_dir())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            let vault_mode = fs::metadata(vault.v2_vault_path())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            let key_mode = fs::metadata(vault.v2_key_path())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(vault_dir_mode, 0o700);
            assert_eq!(vault_mode, 0o600);
            assert_eq!(key_mode, 0o600);
        }

        vault.delete_variant(&variant_id).unwrap();
        assert_eq!(vault.get_variant(&variant_id).unwrap(), None);

        let _ = fs::remove_dir_all(&dir);
    }
}
