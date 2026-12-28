use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::ai::providers::is_supported_provider;
use crate::database::Database;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderVariantRecord {
    pub id: String,
    pub provider_id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub base_url: Option<String>,
    pub enabled: bool,
    pub created_at: String,
    pub updated_at: String,
}

fn normalize_name(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Variant name cannot be empty.".to_string());
    }
    if trimmed.chars().count() > 80 {
        return Err("Variant name cannot exceed 80 characters.".to_string());
    }
    Ok(trimmed.to_string())
}

fn normalize_description(description: Option<&str>) -> Option<String> {
    description
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

pub fn normalize_base_url(base_url: Option<&str>) -> Result<Option<String>, String> {
    let Some(raw) = base_url else {
        return Ok(None);
    };
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok(None);
    }
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err("Base URL must start with http:// or https://.".to_string());
    }
    Ok(Some(trimmed.to_string()))
}

fn validate_provider(provider_id: &str) -> Result<String, String> {
    let trimmed = provider_id.trim();
    if !is_supported_provider(trimmed) {
        return Err(format!("Unsupported AI provider: '{}'", provider_id));
    }
    Ok(trimmed.to_string())
}

fn row_to_variant(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProviderVariantRecord> {
    let enabled_int: i64 = row.get(4)?;
    Ok(ProviderVariantRecord {
        id: row.get(0)?,
        provider_id: row.get(1)?,
        name: row.get(2)?,
        description: row.get(3)?,
        enabled: enabled_int != 0,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
        base_url: row.get(7)?,
    })
}

const VARIANT_SELECT_COLS: &str =
    "id, provider_id, name, description, enabled, created_at, updated_at, base_url";

pub fn list(database: &Database) -> Result<Vec<ProviderVariantRecord>, String> {
    let conn = database.connection()?;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {VARIANT_SELECT_COLS}
             FROM provider_variants
             ORDER BY provider_id ASC, created_at ASC, name ASC"
        ))
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map([], row_to_variant)
        .map_err(|e| e.to_string())?;

    let mut out = Vec::new();
    for item in rows {
        out.push(item.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn list_by_provider(
    database: &Database,
    provider_id: &str,
) -> Result<Vec<ProviderVariantRecord>, String> {
    let provider = validate_provider(provider_id)?;
    let conn = database.connection()?;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {VARIANT_SELECT_COLS}
             FROM provider_variants
             WHERE provider_id = ?1
             ORDER BY created_at ASC, name ASC"
        ))
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map([&provider], row_to_variant)
        .map_err(|e| e.to_string())?;

    let mut out = Vec::new();
    for item in rows {
        out.push(item.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn get(database: &Database, id: &str) -> Result<Option<ProviderVariantRecord>, String> {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let conn = database.connection()?;
    conn.query_row(
        &format!(
            "SELECT {VARIANT_SELECT_COLS}
             FROM provider_variants
             WHERE id = ?1"
        ),
        [trimmed],
        row_to_variant,
    )
    .optional()
    .map_err(|e| e.to_string())
}

pub fn create(
    database: &Database,
    provider_id: &str,
    name: &str,
    description: Option<&str>,
    enabled: bool,
) -> Result<ProviderVariantRecord, String> {
    create_with_base_url(database, provider_id, name, description, None, enabled)
}

pub fn create_with_base_url(
    database: &Database,
    provider_id: &str,
    name: &str,
    description: Option<&str>,
    base_url: Option<&str>,
    enabled: bool,
) -> Result<ProviderVariantRecord, String> {
    let provider = validate_provider(provider_id)?;
    let clean_name = normalize_name(name)?;
    let clean_desc = normalize_description(description);
    let clean_base_url = normalize_base_url(base_url)?;
    let id = Uuid::new_v4().to_string();
    let enabled_int: i64 = if enabled { 1 } else { 0 };

    let conn = database.connection()?;
    let duplicate: bool = conn
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM provider_variants
                WHERE provider_id = ?1 AND lower(trim(name)) = lower(?2)
            )",
            params![&provider, &clean_name],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;

    if duplicate {
        return Err(format!(
            "A variant named '{}' already exists for {}.",
            clean_name, provider
        ));
    }

    conn.execute(
        "INSERT INTO provider_variants (id, provider_id, name, description, base_url, enabled)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            &id,
            &provider,
            &clean_name,
            &clean_desc,
            &clean_base_url,
            enabled_int
        ],
    )
    .map_err(|e| format!("Failed to create provider variant: {e}"))?;

    conn.query_row(
        &format!(
            "SELECT {VARIANT_SELECT_COLS}
             FROM provider_variants
             WHERE id = ?1"
        ),
        [&id],
        row_to_variant,
    )
    .map_err(|e| e.to_string())
}

pub fn update(
    database: &Database,
    id: &str,
    name: &str,
    description: Option<&str>,
) -> Result<ProviderVariantRecord, String> {
    update_with_base_url(database, id, name, description, None)
}

pub fn update_with_base_url(
    database: &Database,
    id: &str,
    name: &str,
    description: Option<&str>,
    base_url: Option<&str>,
) -> Result<ProviderVariantRecord, String> {
    let trimmed_id = id.trim();
    if trimmed_id.is_empty() {
        return Err("Variant ID cannot be empty.".to_string());
    }
    let clean_name = normalize_name(name)?;
    let clean_desc = normalize_description(description);
    let clean_base_url = normalize_base_url(base_url)?;

    let conn = database.connection()?;
    let existing = conn
        .query_row(
            &format!(
                "SELECT {VARIANT_SELECT_COLS}
                 FROM provider_variants
                 WHERE id = ?1"
            ),
            [trimmed_id],
            row_to_variant,
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Provider variant '{}' was not found.", trimmed_id))?;

    let duplicate: bool = conn
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM provider_variants
                WHERE provider_id = ?1 AND lower(trim(name)) = lower(?2) AND id != ?3
            )",
            params![&existing.provider_id, &clean_name, trimmed_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;

    if duplicate {
        return Err(format!(
            "Another variant named '{}' already exists for {}.",
            clean_name, existing.provider_id
        ));
    }

    conn.execute(
        "UPDATE provider_variants
         SET name = ?1, description = ?2, base_url = ?3, updated_at = CURRENT_TIMESTAMP
         WHERE id = ?4",
        params![&clean_name, &clean_desc, &clean_base_url, trimmed_id],
    )
    .map_err(|e| format!("Failed to update provider variant: {e}"))?;

    conn.query_row(
        &format!(
            "SELECT {VARIANT_SELECT_COLS}
             FROM provider_variants
             WHERE id = ?1"
        ),
        [trimmed_id],
        row_to_variant,
    )
    .map_err(|e| e.to_string())
}

pub fn set_enabled(
    database: &Database,
    id: &str,
    enabled: bool,
) -> Result<ProviderVariantRecord, String> {
    let trimmed_id = id.trim();
    if trimmed_id.is_empty() {
        return Err("Variant ID cannot be empty.".to_string());
    }
    let enabled_int: i64 = if enabled { 1 } else { 0 };

    let conn = database.connection()?;
    let updated = conn
        .execute(
            "UPDATE provider_variants
             SET enabled = ?1, updated_at = CURRENT_TIMESTAMP
             WHERE id = ?2",
            params![enabled_int, trimmed_id],
        )
        .map_err(|e| e.to_string())?;

    if updated == 0 {
        return Err(format!("Provider variant '{}' was not found.", trimmed_id));
    }

    conn.query_row(
        &format!(
            "SELECT {VARIANT_SELECT_COLS}
             FROM provider_variants
             WHERE id = ?1"
        ),
        [trimmed_id],
        row_to_variant,
    )
    .map_err(|e| e.to_string())
}

/// Menghapus varian dan membersihkan referensi routing/cache/metadata terkait secara atomik
/// dalam satu transaksi SQLite.
pub fn delete_in_transaction(
    database: &Database,
    id: &str,
    updated_routing_json: Option<&str>,
) -> Result<(), String> {
    let trimmed_id = id.trim();
    if trimmed_id.is_empty() {
        return Err("Variant ID cannot be empty.".to_string());
    }

    let mut conn = database.connection()?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;

    if let Some(routing_json) = updated_routing_json {
        tx.execute(
            "INSERT INTO app_settings (key, value)
             VALUES ('ai.routing', ?1)
             ON CONFLICT(key) DO UPDATE SET
                value = excluded.value,
                updated_at = CURRENT_TIMESTAMP",
            [routing_json],
        )
        .map_err(|e| e.to_string())?;
    }

    let verified_key = format!("security.verified.variant.{trimmed_id}");
    let models_cache_key = format!("ai.models_cache.variant.{trimmed_id}");
    tx.execute(
        "DELETE FROM app_settings WHERE key IN (?1, ?2)",
        params![verified_key, models_cache_key],
    )
    .map_err(|e| e.to_string())?;

    let deleted = tx
        .execute("DELETE FROM provider_variants WHERE id = ?1", [trimmed_id])
        .map_err(|e| e.to_string())?;

    if deleted == 0 {
        return Err(format!("Provider variant '{}' was not found.", trimmed_id));
    }

    tx.commit().map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_db() -> (Database, PathBuf) {
        let path = std::env::temp_dir().join(format!("aera_pv_repo_{}.db", Uuid::new_v4()));
        let db = Database::new(&path).expect("failed to init test db");
        (db, path)
    }

    #[test]
    fn enforces_crud_uniqueness_and_validation_on_provider_variants() {
        let (db, path) = temp_db();

        assert!(db.migration_version().unwrap() >= 4);

        // Reject invalid provider & empty name
        assert!(create(&db, "claude", "Bad", None, true).is_err());
        assert!(create(&db, "openai", "   ", None, true).is_err());

        // Support more than two variants under the same provider
        let v1 = create(
            &db,
            "tokenmurah",
            "TokenMurah Cheap",
            Some("Economy tier"),
            true,
        )
        .unwrap();
        let v2 = create(&db, "tokenmurah", "TokenMurah Performance", None, true).unwrap();
        let v3 = create(&db, "tokenmurah", "TokenMurah Experimental", None, true).unwrap();
        assert_ne!(v1.id, v2.id);
        assert_ne!(v2.id, v3.id);

        // Reject case-insensitive duplicate name under same provider
        assert!(create(&db, "tokenmurah", "  tokenmurah cheap ", None, true).is_err());

        // Same name allowed under different provider if desired
        let oa = create(&db, "openai", "OpenAI Personal", None, true).unwrap();
        assert_eq!(oa.provider_id, "openai");

        // Update name preserves ID & provider
        let renamed = update(&db, &v1.id, "TokenMurah Budget", Some("Updated desc")).unwrap();
        assert_eq!(renamed.id, v1.id);
        assert_eq!(renamed.provider_id, "tokenmurah");
        assert_eq!(renamed.name, "TokenMurah Budget");
        assert_eq!(renamed.description.as_deref(), Some("Updated desc"));

        // Disable & re-enable
        let disabled = set_enabled(&db, &v2.id, false).unwrap();
        assert!(!disabled.enabled);
        let reenabled = set_enabled(&db, &v2.id, true).unwrap();
        assert!(reenabled.enabled);

        assert_eq!(list_by_provider(&db, "tokenmurah").unwrap().len(), 3);
        assert_eq!(list(&db).unwrap().len(), 4);

        delete_in_transaction(&db, &v3.id, None).unwrap();
        assert!(get(&db, &v3.id).unwrap().is_none());

        // Custom provider with base_url
        let custom = create_with_base_url(
            &db,
            "custom",
            "Aivokey",
            None,
            Some("https://api.aivokey.com/v1/"),
            true,
        )
        .unwrap();
        assert_eq!(custom.provider_id, "custom");
        assert_eq!(
            custom.base_url.as_deref(),
            Some("https://api.aivokey.com/v1")
        );

        drop(db);
        let _ = std::fs::remove_file(path);
    }
}
