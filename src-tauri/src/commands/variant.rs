use std::sync::Arc;

use serde::Serialize;
use tauri::{State, command};

use crate::ai::gateway::AIGateway;
use crate::ai::providers::{PROVIDER_CUSTOM, PROVIDER_TOKENMURAH, provider_display_name};
use crate::ai::routing::RoutingConfig;
use crate::database::Database;
use crate::database::repositories::{
    provider_variant::{self, ProviderVariantRecord},
    settings,
};
use crate::security::{CredentialStore, EncryptedVaultStore};
use crate::state::AppState;

const ROUTING_SETTING_KEY: &str = "ai.routing";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProviderVariant {
    pub id: String,
    pub provider_id: String,
    pub name: String,
    pub description: Option<String>,
    pub base_url: Option<String>,
    pub enabled: bool,
    pub configured: bool,
    pub verified: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProviderVariantStatus {
    pub variant_id: String,
    pub provider_id: String,
    pub name: String,
    pub enabled: bool,
    pub configured: bool,
    pub verified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VariantRoutingImpact {
    pub mode: String,
    pub role: String,
}

pub(crate) fn variant_verified_key(variant_id: &str) -> String {
    format!("security.verified.variant.{}", variant_id.trim())
}

pub(crate) fn is_variant_verified(database: &Database, variant_id: &str) -> bool {
    settings::get(database, &variant_verified_key(variant_id))
        .ok()
        .flatten()
        .as_deref()
        == Some("true")
}

fn to_frontend_variant(
    database: &Database,
    store: &dyn CredentialStore,
    record: ProviderVariantRecord,
) -> ProviderVariant {
    let configured = store.has_variant(&record.id).unwrap_or(false);
    let verified = configured && is_variant_verified(database, &record.id);
    ProviderVariant {
        id: record.id,
        provider_id: record.provider_id,
        name: record.name,
        description: record.description,
        base_url: record.base_url,
        enabled: record.enabled,
        configured,
        verified,
        created_at: record.created_at,
        updated_at: record.updated_at,
    }
}

pub(crate) fn list_variants_with_store(
    database: &Database,
    store: &dyn CredentialStore,
) -> Result<Vec<ProviderVariant>, String> {
    let records = provider_variant::list(database)?;
    Ok(records
        .into_iter()
        .map(|rec| to_frontend_variant(database, store, rec))
        .collect())
}

fn resolve_default_variant_name(database: &Database, provider_id: &str) -> String {
    let existing = provider_variant::list_by_provider(database, provider_id).unwrap_or_default();
    let base = "Default";
    if !existing
        .iter()
        .any(|v| v.name.trim().eq_ignore_ascii_case(base))
    {
        return base.to_string();
    }
    let mut index = 2usize;
    loop {
        let candidate = format!("{base} {index}");
        if !existing
            .iter()
            .any(|v| v.name.trim().eq_ignore_ascii_case(&candidate))
        {
            return candidate;
        }
        index += 1;
    }
}

pub(crate) fn create_variant_with_store(
    database: &Database,
    store: &dyn CredentialStore,
    provider_id: &str,
    name: &str,
    description: Option<&str>,
    api_key: &str,
    enabled: bool,
) -> Result<ProviderVariant, String> {
    create_variant_with_store_and_base_url(
        database,
        store,
        provider_id,
        name,
        description,
        None,
        api_key,
        enabled,
    )
}

pub(crate) fn create_variant_with_store_and_base_url(
    database: &Database,
    store: &dyn CredentialStore,
    provider_id: &str,
    name: &str,
    description: Option<&str>,
    base_url: Option<&str>,
    api_key: &str,
    enabled: bool,
) -> Result<ProviderVariant, String> {
    let trimmed_key = api_key.trim();
    if trimmed_key.is_empty() {
        return Err("API key cannot be empty.".to_string());
    }

    let clean_base_url = provider_variant::normalize_base_url(base_url)?;
    if provider_id.trim() == PROVIDER_CUSTOM && clean_base_url.is_none() {
        return Err(
            "Base URL is required for Custom (OpenAI-Compatible) provider (e.g. https://api.example.com/v1)."
                .to_string(),
        );
    }

    let resolved_name = if name.trim().is_empty() {
        resolve_default_variant_name(database, provider_id)
    } else {
        name.trim().to_string()
    };

    let created = provider_variant::create_with_base_url(
        database,
        provider_id,
        &resolved_name,
        description,
        clean_base_url.as_deref(),
        enabled,
    )?;
    if let Err(err) = store.save_variant(&created.id, trimmed_key) {
        let _ = provider_variant::delete_in_transaction(database, &created.id, None);
        return Err(err);
    }

    // Verifikasi readback aman sebelum mengembalikan status ke UI
    if store.get_variant(&created.id)?.as_deref() != Some(trimmed_key) {
        let _ = store.delete_variant(&created.id);
        let _ = provider_variant::delete_in_transaction(database, &created.id, None);
        return Err("Credential verification after saving failed.".to_string());
    }

    let _ = settings::set(database, &variant_verified_key(&created.id), "unknown");
    Ok(to_frontend_variant(database, store, created))
}

pub(crate) fn update_variant_with_store(
    database: &Database,
    store: &dyn CredentialStore,
    variant_id: &str,
    name: &str,
    description: Option<&str>,
    api_key: Option<&str>,
) -> Result<ProviderVariant, String> {
    let existing = provider_variant::get(database, variant_id)?;
    update_variant_with_store_and_base_url(
        database,
        store,
        variant_id,
        name,
        description,
        existing.and_then(|v| v.base_url).as_deref(),
        api_key,
    )
}

pub(crate) fn update_variant_with_store_and_base_url(
    database: &Database,
    store: &dyn CredentialStore,
    variant_id: &str,
    name: &str,
    description: Option<&str>,
    base_url: Option<&str>,
    api_key: Option<&str>,
) -> Result<ProviderVariant, String> {
    let existing = provider_variant::get(database, variant_id)?
        .ok_or_else(|| format!("Provider variant '{}' was not found.", variant_id))?;
    let clean_base_url = provider_variant::normalize_base_url(base_url)?;
    if existing.provider_id == PROVIDER_CUSTOM && clean_base_url.is_none() {
        return Err(
            "Base URL is required for Custom (OpenAI-Compatible) provider (e.g. https://api.example.com/v1)."
                .to_string(),
        );
    }

    let updated = provider_variant::update_with_base_url(
        database,
        variant_id,
        name,
        description,
        clean_base_url.as_deref(),
    )?;

    if let Some(raw_key) = api_key {
        let trimmed = raw_key.trim();
        if !trimmed.is_empty() {
            store.save_variant(&updated.id, trimmed)?;
            if store.get_variant(&updated.id)?.as_deref() != Some(trimmed) {
                return Err("Credential verification after update failed.".to_string());
            }
            let _ = settings::set(database, &variant_verified_key(&updated.id), "unknown");
        }
    }

    Ok(to_frontend_variant(database, store, updated))
}

pub(crate) fn set_variant_enabled_with_store(
    database: &Database,
    store: &dyn CredentialStore,
    variant_id: &str,
    enabled: bool,
) -> Result<ProviderVariant, String> {
    // Menonaktifkan varian TIDAK pernah menghapus kredensialnya
    let updated = provider_variant::set_enabled(database, variant_id, enabled)?;
    Ok(to_frontend_variant(database, store, updated))
}

pub(crate) fn inspect_variant_routing_impact(
    database: &Database,
    variant_id: &str,
) -> Result<Vec<VariantRoutingImpact>, String> {
    let Some(raw) = settings::get(database, ROUTING_SETTING_KEY)? else {
        return Ok(Vec::new());
    };
    let Ok(config) = serde_json::from_str::<RoutingConfig>(&raw) else {
        return Ok(Vec::new());
    };

    Ok(config
        .affected_modes_for_variant(variant_id)
        .into_iter()
        .map(|(mode, role)| VariantRoutingImpact {
            mode: mode.to_string(),
            role: role.to_string(),
        })
        .collect())
}

pub(crate) fn delete_variant_with_store(
    database: &Database,
    store: &dyn CredentialStore,
    variant_id: &str,
    clear_routing_references: bool,
) -> Result<(), String> {
    let variant = provider_variant::get(database, variant_id)?
        .ok_or_else(|| format!("Provider variant '{}' was not found.", variant_id))?;

    let mut updated_routing_json: Option<String> = None;
    if let Some(raw) = settings::get(database, ROUTING_SETTING_KEY)? {
        if let Ok(mut config) = serde_json::from_str::<RoutingConfig>(&raw) {
            let affected = config.affected_modes_for_variant(&variant.id);
            if !affected.is_empty() {
                if !clear_routing_references {
                    let details: Vec<String> = affected
                        .into_iter()
                        .map(|(m, r)| format!("{m} ({r})"))
                        .collect();
                    return Err(format!(
                        "Variant '{}' ({}) is referenced by active routing: {}. Confirm deletion to update those routes cleanly.",
                        variant.name,
                        provider_display_name(&variant.provider_id),
                        details.join(", ")
                    ));
                }

                if config.clear_variant_references(&variant.id) {
                    updated_routing_json = Some(
                        serde_json::to_string(&config)
                            .map_err(|e| format!("Failed to update routing references: {e}"))?,
                    );
                }
            }
        }
    }

    provider_variant::delete_in_transaction(
        database,
        &variant.id,
        updated_routing_json.as_deref(),
    )?;

    // Setelah transaksi SQLite berhasil, hapus kredensial varian terkait dari vault
    store.delete_variant(&variant.id)?;
    Ok(())
}

#[command]
pub fn list_provider_variants(state: State<'_, AppState>) -> Result<Vec<ProviderVariant>, String> {
    let store = EncryptedVaultStore::new(&state.app_data_dir);
    list_variants_with_store(&state.database, &store)
}

#[command]
pub async fn create_provider_variant(
    provider_id: String,
    name: String,
    description: Option<String>,
    base_url: Option<String>,
    api_key: String,
    enabled: Option<bool>,
    state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
) -> Result<ProviderVariant, String> {
    let is_enabled = enabled.unwrap_or(true);
    let store = EncryptedVaultStore::new(&state.app_data_dir);
    let created = create_variant_with_store_and_base_url(
        &state.database,
        &store,
        &provider_id,
        &name,
        description.as_deref(),
        base_url.as_deref(),
        &api_key,
        is_enabled,
    )?;

    if is_enabled
        && (created.provider_id == PROVIDER_TOKENMURAH || created.provider_id == PROVIDER_CUSTOM)
    {
        if let Ok(Some(record)) = provider_variant::get(&state.database, &created.id) {
            let _ = crate::commands::ai::list_models_for_variant_with_store(
                &state.database,
                gateway.as_ref(),
                &store,
                &created.provider_id,
                &record,
                true,
            )
            .await;
        }
    }

    Ok(created)
}

#[command]
pub fn update_provider_variant(
    variant_id: String,
    name: String,
    description: Option<String>,
    base_url: Option<String>,
    api_key: Option<String>,
    state: State<'_, AppState>,
) -> Result<ProviderVariant, String> {
    let store = EncryptedVaultStore::new(&state.app_data_dir);
    update_variant_with_store_and_base_url(
        &state.database,
        &store,
        &variant_id,
        &name,
        description.as_deref(),
        base_url.as_deref(),
        api_key.as_deref(),
    )
}

#[command]
pub fn set_provider_variant_enabled(
    variant_id: String,
    enabled: bool,
    state: State<'_, AppState>,
) -> Result<ProviderVariant, String> {
    let store = EncryptedVaultStore::new(&state.app_data_dir);
    set_variant_enabled_with_store(&state.database, &store, &variant_id, enabled)
}

#[command]
pub fn inspect_provider_variant_impact(
    variant_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<VariantRoutingImpact>, String> {
    inspect_variant_routing_impact(&state.database, &variant_id)
}

#[command]
pub fn delete_provider_variant(
    variant_id: String,
    clear_routing_references: Option<bool>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let store = EncryptedVaultStore::new(&state.app_data_dir);
    delete_variant_with_store(
        &state.database,
        &store,
        &variant_id,
        clear_routing_references.unwrap_or(false),
    )
}

#[command]
pub fn save_provider_variant_credential(
    variant_id: String,
    api_key: String,
    state: State<'_, AppState>,
) -> Result<ProviderVariant, String> {
    let record = provider_variant::get(&state.database, &variant_id)?
        .ok_or_else(|| format!("Provider variant '{}' was not found.", variant_id))?;
    let store = EncryptedVaultStore::new(&state.app_data_dir);
    store.save_variant(&record.id, &api_key)?;
    let _ = settings::set(
        &state.database,
        &variant_verified_key(&record.id),
        "unknown",
    );
    Ok(to_frontend_variant(&state.database, &store, record))
}

#[command]
pub fn delete_provider_variant_credential(
    variant_id: String,
    state: State<'_, AppState>,
) -> Result<ProviderVariant, String> {
    let record = provider_variant::get(&state.database, &variant_id)?
        .ok_or_else(|| format!("Provider variant '{}' was not found.", variant_id))?;
    let store = EncryptedVaultStore::new(&state.app_data_dir);
    store.delete_variant(&record.id)?;
    let _ = settings::set(
        &state.database,
        &variant_verified_key(&record.id),
        "unknown",
    );
    Ok(to_frontend_variant(&state.database, &store, record))
}

#[command]
pub fn list_provider_variant_statuses(
    state: State<'_, AppState>,
) -> Result<Vec<ProviderVariantStatus>, String> {
    let store = EncryptedVaultStore::new(&state.app_data_dir);
    let variants = list_variants_with_store(&state.database, &store)?;
    Ok(variants
        .into_iter()
        .map(|v| ProviderVariantStatus {
            variant_id: v.id,
            provider_id: v.provider_id,
            name: v.name,
            enabled: v.enabled,
            configured: v.configured,
            verified: v.verified,
        })
        .collect())
}
