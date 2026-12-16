use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use ring::pbkdf2;
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::params;

use crate::database::Database;

pub const APP_ENC_PREFIX: &str = "AERA_ENC_V1:";
pub const LOCK_ENC_PREFIX: &str = "AERA_LOCK_V1:";
const LOCK_VERIFIER_PLAINTEXT: &str = "AERA_CONVERSATION_LOCK_OK_V1";
const PBKDF2_ITERATIONS: u32 = 100_000;
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;
const SALT_LEN: usize = 16;

static APP_CONVERSATION_KEY: OnceLock<Mutex<Option<[u8; KEY_LEN]>>> = OnceLock::new();
static UNLOCKED_KEYS: OnceLock<Mutex<HashMap<String, [u8; KEY_LEN]>>> = OnceLock::new();

fn unlocked_map() -> &'static Mutex<HashMap<String, [u8; KEY_LEN]>> {
    UNLOCKED_KEYS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn app_key_cell() -> &'static Mutex<Option<[u8; KEY_LEN]>> {
    APP_CONVERSATION_KEY.get_or_init(|| Mutex::new(None))
}

fn load_or_create_key_file(path: &Path) -> Result<[u8; KEY_LEN], String> {
    if path.exists() {
        let bytes = fs::read(path).map_err(|e| format!("Failed reading conversation key: {e}"))?;
        if bytes.len() == KEY_LEN {
            let mut key = [0u8; KEY_LEN];
            key.copy_from_slice(&bytes);
            return Ok(key);
        }
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating vault dir: {e}"))?;
    }

    let rng = SystemRandom::new();
    let mut key = [0u8; KEY_LEN];
    rng.fill(&mut key)
        .map_err(|_| "Failed generating random conversation encryption key".to_string())?;

    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)
        .map_err(|e| format!("Failed writing conversation key: {e}"))?;
    file.write_all(&key)
        .map_err(|e| format!("Failed persisting conversation key: {e}"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }

    Ok(key)
}

/// Initializes the local at-rest encryption key from `<app_data_dir>/vault/.conversation.key`.
pub fn init_app_data_dir(app_data_dir: &Path) -> Result<(), String> {
    let key_path: PathBuf = app_data_dir.join("vault").join(".conversation.key");
    let key = load_or_create_key_file(&key_path)?;
    let mut guard = app_key_cell()
        .lock()
        .map_err(|_| "App conversation key lock poisoned".to_string())?;
    *guard = Some(key);
    Ok(())
}

fn get_app_key() -> Result<[u8; KEY_LEN], String> {
    let mut guard = app_key_cell()
        .lock()
        .map_err(|_| "App conversation key lock poisoned".to_string())?;
    if let Some(key) = *guard {
        return Ok(key);
    }
    // Fallback ephemeral key for isolated unit tests that don't call init_app_data_dir
    let rng = SystemRandom::new();
    let mut key = [0u8; KEY_LEN];
    rng.fill(&mut key)
        .map_err(|_| "Failed generating fallback conversation key".to_string())?;
    *guard = Some(key);
    Ok(key)
}

fn derive_password_key(password: &str, salt: &[u8]) -> [u8; KEY_LEN] {
    let mut derived = [0u8; KEY_LEN];
    let iters = NonZeroU32::new(PBKDF2_ITERATIONS).expect("non-zero iterations");
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        iters,
        salt,
        password.as_bytes(),
        &mut derived,
    );
    derived
}

fn encrypt_with_key(key_bytes: &[u8; KEY_LEN], plaintext: &str, aad_str: &str) -> Result<String, String> {
    let rng = SystemRandom::new();
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rng.fill(&mut nonce_bytes)
        .map_err(|_| "Failed generating encryption nonce".to_string())?;

    let unbound = UnboundKey::new(&CHACHA20_POLY1305, key_bytes)
        .map_err(|_| "Invalid ChaCha20-Poly1305 key".to_string())?;
    let key = LessSafeKey::new(unbound);
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let mut in_out = plaintext.as_bytes().to_vec();
    key.seal_in_place_append_tag(nonce, Aad::from(aad_str.as_bytes()), &mut in_out)
        .map_err(|_| "Failed encrypting conversation content".to_string())?;

    let mut combined = Vec::with_capacity(NONCE_LEN + in_out.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&in_out);
    Ok(BASE64.encode(combined))
}

fn decrypt_with_key(key_bytes: &[u8; KEY_LEN], encoded: &str, aad_str: &str) -> Result<String, String> {
    let raw = BASE64
        .decode(encoded.trim())
        .map_err(|_| "Invalid encrypted payload encoding".to_string())?;
    if raw.len() <= NONCE_LEN {
        return Err("Encrypted payload is truncated".to_string());
    }

    let mut nonce_bytes = [0u8; NONCE_LEN];
    nonce_bytes.copy_from_slice(&raw[..NONCE_LEN]);
    let mut ciphertext = raw[NONCE_LEN..].to_vec();

    let unbound = UnboundKey::new(&CHACHA20_POLY1305, key_bytes)
        .map_err(|_| "Invalid ChaCha20-Poly1305 key".to_string())?;
    let key = LessSafeKey::new(unbound);
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let plain_bytes = key
        .open_in_place(nonce, Aad::from(aad_str.as_bytes()), &mut ciphertext)
        .map_err(|_| "Decryption failed (wrong password or corrupted data)".to_string())?;

    String::from_utf8(plain_bytes.to_vec())
        .map_err(|_| "Decrypted content is not valid UTF-8".to_string())
}

pub fn is_conversation_unlocked_in_ram(conversation_id: &str) -> bool {
    unlocked_map()
        .lock()
        .map(|m| m.contains_key(conversation_id))
        .unwrap_or(false)
}

fn get_unlocked_key(conversation_id: &str) -> Option<[u8; KEY_LEN]> {
    unlocked_map()
        .lock()
        .ok()
        .and_then(|m| m.get(conversation_id).copied())
}

fn set_unlocked_key(conversation_id: &str, key: [u8; KEY_LEN]) {
    if let Ok(mut m) = unlocked_map().lock() {
        m.insert(conversation_id.to_string(), key);
    }
}

pub fn relock_conversation(conversation_id: &str) {
    if let Ok(mut m) = unlocked_map().lock() {
        m.remove(conversation_id);
    }
}

pub fn is_conversation_locked_in_db(database: &Database, conversation_id: &str) -> Result<bool, String> {
    let conn = database.connection()?;
    let locked: i64 = conn
        .query_row(
            "SELECT COALESCE(is_locked, 0) FROM conversations WHERE id = ?1",
            [conversation_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    Ok(locked != 0)
}

/// Encrypts a message before writing to SQLite.
/// - Locked conversation: requires active RAM unlock key and encrypts with `AERA_LOCK_V1:`.
/// - Normal conversation: encrypts transparently at-rest with `AERA_ENC_V1:`.
pub fn encrypt_message_content(
    is_locked: bool,
    conversation_id: &str,
    plaintext: &str,
) -> Result<String, String> {
    if is_locked {
        let key = get_unlocked_key(conversation_id)
            .ok_or_else(|| "CONVERSATION_LOCKED".to_string())?;
        let enc = encrypt_with_key(&key, plaintext, conversation_id)?;
        Ok(format!("{LOCK_ENC_PREFIX}{enc}"))
    } else {
        let key = get_app_key()?;
        let enc = encrypt_with_key(&key, plaintext, conversation_id)?;
        Ok(format!("{APP_ENC_PREFIX}{enc}"))
    }
}

/// Decrypts a stored SQLite message content string.
/// Handles `AERA_LOCK_V1:`, `AERA_ENC_V1:`, and legacy plaintext rows transparently.
pub fn decrypt_message_content(
    conversation_id: &str,
    stored: &str,
) -> Result<String, String> {
    if let Some(payload) = stored.strip_prefix(LOCK_ENC_PREFIX) {
        let key = get_unlocked_key(conversation_id)
            .ok_or_else(|| "CONVERSATION_LOCKED".to_string())?;
        return decrypt_with_key(&key, payload, conversation_id);
    }
    if let Some(payload) = stored.strip_prefix(APP_ENC_PREFIX) {
        let key = get_app_key()?;
        return decrypt_with_key(&key, payload, conversation_id);
    }
    // Legacy plaintext row
    Ok(stored.to_string())
}

/// Locks a conversation with a per-conversation password (PBKDF2-HMAC-SHA256 + ChaCha20-Poly1305),
/// re-encrypts all of its messages in SQLite, removes them from FTS, and drops any RAM key.
pub fn lock_conversation(
    database: &Database,
    conversation_id: &str,
    password: &str,
) -> Result<(), String> {
    let trimmed_pw = password.trim();
    if trimmed_pw.chars().count() < 4 {
        return Err("Password minimal 4 karakter.".to_string());
    }

    let mut conn = database.connection()?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;

    let already_locked: i64 = tx
        .query_row(
            "SELECT COALESCE(is_locked, 0) FROM conversations WHERE id = ?1",
            [conversation_id],
            |row| row.get(0),
        )
        .map_err(|_| "Conversation not found".to_string())?;
    if already_locked != 0 {
        return Err("Conversation ini sudah terkunci.".to_string());
    }

    let rng = SystemRandom::new();
    let mut salt = [0u8; SALT_LEN];
    rng.fill(&mut salt)
        .map_err(|_| "Failed generating password salt".to_string())?;
    let pw_key = derive_password_key(trimmed_pw, &salt);
    let verifier = encrypt_with_key(&pw_key, LOCK_VERIFIER_PLAINTEXT, conversation_id)?;

    // Read all existing messages and re-encrypt them under the password-derived key
    let existing: Vec<(String, String)> = {
        let mut stmt = tx
            .prepare("SELECT id, content FROM messages WHERE conversation_id = ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([conversation_id], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?
    };

    for (msg_id, stored) in existing {
        let plain = decrypt_message_content(conversation_id, &stored)?;
        let re_enc = format!(
            "{LOCK_ENC_PREFIX}{}",
            encrypt_with_key(&pw_key, &plain, conversation_id)?
        );
        tx.execute(
            "UPDATE messages SET content = ?1 WHERE id = ?2",
            params![re_enc, msg_id],
        )
        .map_err(|e| e.to_string())?;
    }

    tx.execute(
        "UPDATE conversations
         SET is_locked = 1, lock_salt = ?1, lock_verifier = ?2
         WHERE id = ?3",
        params![BASE64.encode(salt), verifier, conversation_id],
    )
    .map_err(|e| e.to_string())?;

    // Purge any FTS plaintext rows for this conversation (ignore if FTS table is absent)
    let _ = tx.execute(
        "DELETE FROM conversation_search_fts WHERE conversation_id = ?1 AND source_type = 'message'",
        [conversation_id],
    );

    tx.commit().map_err(|e| e.to_string())?;
    relock_conversation(conversation_id);
    Ok(())
}

/// Verifies password and stores the derived 32-byte key in RAM for the current app session.
pub fn unlock_conversation(
    database: &Database,
    conversation_id: &str,
    password: &str,
) -> Result<(), String> {
    let conn = database.connection()?;
    let (is_locked, salt_opt, verifier_opt): (i64, Option<String>, Option<String>) = conn
        .query_row(
            "SELECT COALESCE(is_locked, 0), lock_salt, lock_verifier FROM conversations WHERE id = ?1",
            [conversation_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(|_| "Conversation not found".to_string())?;

    if is_locked == 0 {
        return Ok(());
    }

    let salt_b64 = salt_opt.ok_or_else(|| "Lock salt missing".to_string())?;
    let verifier = verifier_opt.ok_or_else(|| "Lock verifier missing".to_string())?;
    let salt = BASE64
        .decode(salt_b64.trim())
        .map_err(|_| "Invalid lock salt".to_string())?;

    let pw_key = derive_password_key(password.trim(), &salt);
    let verified = decrypt_with_key(&pw_key, &verifier, conversation_id)
        .map_err(|_| "Password salah.".to_string())?;
    if verified != LOCK_VERIFIER_PLAINTEXT {
        return Err("Password salah.".to_string());
    }

    set_unlocked_key(conversation_id, pw_key);
    Ok(())
}

/// Permanently removes password lock after verifying password, re-encrypting messages back to `AERA_ENC_V1:`.
pub fn remove_conversation_lock(
    database: &Database,
    conversation_id: &str,
    password: &str,
) -> Result<(), String> {
    unlock_conversation(database, conversation_id, password)?;
    let pw_key = get_unlocked_key(conversation_id)
        .ok_or_else(|| "Failed to load unlocked key".to_string())?;
    let app_key = get_app_key()?;

    let mut conn = database.connection()?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;

    let existing: Vec<(String, String)> = {
        let mut stmt = tx
            .prepare("SELECT id, content FROM messages WHERE conversation_id = ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([conversation_id], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?
    };

    for (msg_id, stored) in existing {
        let plain = if let Some(payload) = stored.strip_prefix(LOCK_ENC_PREFIX) {
            decrypt_with_key(&pw_key, payload, conversation_id)?
        } else {
            decrypt_message_content(conversation_id, &stored)?
        };
        let re_enc = format!(
            "{APP_ENC_PREFIX}{}",
            encrypt_with_key(&app_key, &plain, conversation_id)?
        );
        tx.execute(
            "UPDATE messages SET content = ?1 WHERE id = ?2",
            params![re_enc, msg_id],
        )
        .map_err(|e| e.to_string())?;
    }

    tx.execute(
        "UPDATE conversations
         SET is_locked = 0, lock_salt = NULL, lock_verifier = NULL
         WHERE id = ?1",
        [conversation_id],
    )
    .map_err(|e| e.to_string())?;

    tx.commit().map_err(|e| e.to_string())?;
    relock_conversation(conversation_id);
    Ok(())
}

/// Idempotent startup migration: encrypts any legacy plaintext messages in unlocked conversations
/// to `AERA_ENC_V1:` so every conversation in `aera.db` is encrypted at rest.
pub fn encrypt_plaintext_messages_at_rest(database: &Database) -> Result<usize, String> {
    let app_key = get_app_key()?;
    let mut conn = database.connection()?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;

    let targets: Vec<(String, String, String)> = {
        let mut stmt = tx
            .prepare(
                "SELECT m.id, m.conversation_id, m.content
                 FROM messages m
                 JOIN conversations c ON c.id = m.conversation_id
                 WHERE COALESCE(c.is_locked, 0) = 0
                   AND m.content NOT LIKE 'AERA_ENC_V1:%'
                   AND m.content NOT LIKE 'AERA_LOCK_V1:%'",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?
    };

    let count = targets.len();
    for (msg_id, conv_id, plain) in targets {
        let enc = format!(
            "{APP_ENC_PREFIX}{}",
            encrypt_with_key(&app_key, &plain, &conv_id)?
        );
        tx.execute(
            "UPDATE messages SET content = ?1 WHERE id = ?2",
            params![enc, msg_id],
        )
        .map_err(|e| e.to_string())?;
    }

    // Clear plaintext from legacy FTS table so raw SQLite inspection never leaks message content
    if count > 0 {
        let _ = tx.execute(
            "DELETE FROM conversation_search_fts WHERE source_type = 'message'",
            [],
        );
    }

    tx.commit().map_err(|e| e.to_string())?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::{conversation, message};
    use uuid::Uuid;

    fn temp_db() -> (Database, PathBuf) {
        let path = std::env::temp_dir().join(format!("aera_crypto_test_{}.db", Uuid::new_v4()));
        let db = Database::new(&path).expect("init test db");
        (db, path)
    }

    #[test]
    fn encrypts_at_rest_and_locks_unlocks_with_password() {
        let (db, path) = temp_db();
        let conv = conversation::create(&db, "Secret Plan".to_string()).unwrap();
        let saved = message::create(
            &db,
            conv.id.clone(),
            "user".to_string(),
            "Top secret launch code 999".to_string(),
            None,
            Some("quick".to_string()),
        )
        .unwrap();
        assert_eq!(saved.content, "Top secret launch code 999");

        // Verify raw SQLite column is encrypted (AERA_ENC_V1:) and does NOT contain plaintext
        {
            let conn = db.connection().unwrap();
            let raw: String = conn
                .query_row("SELECT content FROM messages WHERE id = ?1", [&saved.id], |r| r.get(0))
                .unwrap();
            assert!(raw.starts_with(APP_ENC_PREFIX));
            assert!(!raw.contains("Top secret"));
        }

        // Lock with password -> messages re-encrypted with AERA_LOCK_V1: and reading fails without unlock
        lock_conversation(&db, &conv.id, "myPass123").unwrap();
        assert!(message::list(&db, conv.id.clone()).is_err());

        {
            let conn = db.connection().unwrap();
            let raw: String = conn
                .query_row("SELECT content FROM messages WHERE id = ?1", [&saved.id], |r| r.get(0))
                .unwrap();
            assert!(raw.starts_with(LOCK_ENC_PREFIX));
        }

        // Wrong password rejected
        assert!(unlock_conversation(&db, &conv.id, "wrongPass").is_err());

        // Correct password unlocks in RAM and decrypts cleanly
        unlock_conversation(&db, &conv.id, "myPass123").unwrap();
        let msgs = message::list(&db, conv.id.clone()).unwrap();
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].content, "Top secret launch code 999");

        // Re-lock drops RAM key immediately
        relock_conversation(&conv.id);
        assert!(message::list(&db, conv.id.clone()).is_err());

        // Remove lock permanently restores AERA_ENC_V1 access
        remove_conversation_lock(&db, &conv.id, "myPass123").unwrap();
        let msgs_after = message::list(&db, conv.id.clone()).unwrap();
        assert_eq!(msgs_after[0].content, "Top secret launch code 999");

        drop(db);
        let _ = fs::remove_file(path);
    }
}
