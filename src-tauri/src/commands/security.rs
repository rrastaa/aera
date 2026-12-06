use tauri::{State, command};

use crate::ai::providers::SUPPORTED_PROVIDERS;
use crate::ai::variant_migration::default_variant_name_for_provider;
use crate::database::repositories::{provider_variant, settings};
use crate::security::{
    self, CredentialStorageSecurityInfo, CredentialStore, EncryptedVaultStore,
    ProviderCredentialStatus, validate_provider_id,
};
use crate::state::AppState;

fn has_key_setting_key(provider: &str) -> Result<String, String> {
    validate_provider_id(provider)?;
    Ok(format!("security.has_key.{provider}"))
}

pub fn verified_setting_key(provider: &str) -> Result<String, String> {
    validate_provider_id(provider)?;
    Ok(format!("security.verified.{provider}"))
}

#[command]
pub fn get_credential_storage_security_info() -> CredentialStorageSecurityInfo {
    security::credential_storage_security_info()
}

/// Kompatibilitas mundur: menyimpan API key dengan membuat/memperbarui varian default provider tersebut.
#[command]
pub fn save_api_key(
    provider: String,
    api_key: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let setting_key = has_key_setting_key(&provider)?;
    let verified_key = verified_setting_key(&provider)?;
    let store = EncryptedVaultStore::new(&state.app_data_dir);

    let variants = provider_variant::list_by_provider(&state.database, &provider)?;
    if let Some(target) = variants.first() {
        store.save_variant(&target.id, &api_key)?;
        let _ = settings::set(
            &state.database,
            &format!("security.verified.variant.{}", target.id),
            "unknown",
        );
    } else {
        let created = provider_variant::create(
            &state.database,
            &provider,
            default_variant_name_for_provider(&provider),
            None,
            true,
        )?;
        if let Err(err) = store.save_variant(&created.id, &api_key) {
            let _ = provider_variant::delete_in_transaction(&state.database, &created.id, None);
            return Err(err);
        }
    }

    let _ = settings::set(&state.database, &verified_key, "unknown");
    settings::set(&state.database, &setting_key, "true")
}

#[command]
pub fn has_api_key(provider: String, state: State<'_, AppState>) -> Result<bool, String> {
    let setting_key = has_key_setting_key(&provider)?;
    let store = EncryptedVaultStore::new(&state.app_data_dir);
    let variants = provider_variant::list_by_provider(&state.database, &provider)?;
    let exists = variants
        .iter()
        .any(|v| v.enabled && store.has_variant(&v.id).unwrap_or(false))
        || store.has(&provider)?;
    let _ = settings::set(
        &state.database,
        &setting_key,
        if exists { "true" } else { "false" },
    );
    Ok(exists)
}

#[command]
pub fn delete_api_key(provider: String, state: State<'_, AppState>) -> Result<(), String> {
    let setting_key = has_key_setting_key(&provider)?;
    let verified_key = verified_setting_key(&provider)?;
    let store = EncryptedVaultStore::new(&state.app_data_dir);

    for v in provider_variant::list_by_provider(&state.database, &provider)? {
        store.delete_variant(&v.id)?;
    }
    store.delete(&provider)?;
    let _ = settings::set(&state.database, &verified_key, "unknown");
    settings::set(&state.database, &setting_key, "false")
}

#[command]
pub fn list_provider_credential_statuses(
    state: State<'_, AppState>,
) -> Result<Vec<ProviderCredentialStatus>, String> {
    let store = EncryptedVaultStore::new(&state.app_data_dir);
    let all_variants = provider_variant::list(&state.database)?;
    let mut statuses = Vec::with_capacity(SUPPORTED_PROVIDERS.len());

    for provider in SUPPORTED_PROVIDERS {
        let matching: Vec<_> = all_variants
            .iter()
            .filter(|v| {
                v.provider_id == provider && v.enabled && store.has_variant(&v.id).unwrap_or(false)
            })
            .collect();

        let configured = !matching.is_empty() || store.has(provider)?;
        let verified = if matching.iter().any(|v| {
            settings::get(
                &state.database,
                &format!("security.verified.variant.{}", v.id),
            )
            .ok()
            .flatten()
            .as_deref()
                == Some("true")
        }) {
            Some(true)
        } else if !matching.is_empty()
            && matching.iter().all(|v| {
                settings::get(
                    &state.database,
                    &format!("security.verified.variant.{}", v.id),
                )
                .ok()
                .flatten()
                .as_deref()
                    == Some("false")
            })
        {
            Some(false)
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
