use serde::{Deserialize, Serialize};

use crate::ai::providers::{
    AIResponseMode, PROVIDER_CUSTOM, PROVIDER_GEMINI, PROVIDER_OPENAI, PROVIDER_TOKENMURAH,
    SUPPORTED_PROVIDERS,
};
use crate::ai::routing::RoutingConfig;
use crate::database::Database;
use crate::database::repositories::{provider_variant, settings};
use crate::security::CredentialStore;

const ROUTING_SETTING_KEY: &str = "ai.routing";

pub fn default_variant_name_for_provider(provider_id: &str) -> &'static str {
    match provider_id {
        PROVIDER_TOKENMURAH => "TokenMurah Default",
        PROVIDER_OPENAI => "OpenAI Default",
        PROVIDER_GEMINI => "Gemini Default",
        PROVIDER_CUSTOM => "Custom Default",
        _ => "Default Variant",
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariantMigrationReport {
    pub created_default_variants: Vec<String>,
    pub migrated_credentials: Vec<String>,
    pub removed_legacy_credentials: Vec<String>,
    pub updated_routing_modes: Vec<String>,
    pub unmigrated_routing_notices: Vec<String>,
}

/// Memigrasikan kredensial provider-level lama (jika ada) dan konfigurasi `ai.routing` lama
/// ke entitas `provider_variants` default secara idempoten, aman, dan terverifikasi.
///
/// PRINSIP KEAMANAN MIGRASI:
/// 1. Hanya membuat varian default untuk provider yang benar-benar memiliki kredensial lama
///    (atau telah dibuat varian defaultnya sebelumnya).
/// 2. Menulis kredensial varian baru dan MEMVERIFIKASI baca ulang (`get_variant == legacy_key`)
///    sebelum menandai selesai atau menghapus kunci provider lama.
/// 3. Jika penyimpanan atau verifikasi gagal, rollback varian baru yang dibuat pada langkah ini
///    dan JANGAN hapus kunci provider lama agar tidak ada data kredensial yang hilang.
/// 4. Idempoten pada startup berulang: tidak pernah membuat varian default ganda.
pub fn migrate_legacy_provider_credentials(
    database: &Database,
    credentials: &dyn CredentialStore,
) -> Result<VariantMigrationReport, String> {
    let mut report = VariantMigrationReport::default();
    let mut default_variant_by_provider: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();

    for provider_id in SUPPORTED_PROVIDERS {
        let existing_variants = provider_variant::list_by_provider(database, provider_id)?;
        let default_name = default_variant_name_for_provider(provider_id);

        if let Some(legacy_key) = credentials.get(provider_id)? {
            // Pilih varian default yang sudah ada (jika merupakan sisa migrasi sebelumnya) atau buat baru.
            let (variant, newly_created) = if let Some(existing_default) = existing_variants
                .iter()
                .find(|v| v.name.eq_ignore_ascii_case(default_name))
            {
                (existing_default.clone(), false)
            } else if existing_variants.len() == 1
                && !credentials.has_variant(&existing_variants[0].id)?
            {
                (existing_variants[0].clone(), false)
            } else {
                // Pastikan tidak menabrak nama varian kustom user
                let candidate_name = if existing_variants.is_empty() {
                    default_name.to_string()
                } else {
                    format!("{default_name} (Migrated)")
                };
                let created = provider_variant::create(
                    database,
                    provider_id,
                    &candidate_name,
                    Some("Automatically migrated from provider-level credential"),
                    true,
                )?;
                report.created_default_variants.push(created.id.clone());
                (created, true)
            };

            // Jika varian belum punya kredensial (atau masih kosong), salin lalu VERIFIKASI baca ulang!
            let current_variant_key = credentials.get_variant(&variant.id)?;
            if current_variant_key.as_deref() != Some(legacy_key.as_str()) {
                if let Err(err) = credentials.save_variant(&variant.id, &legacy_key) {
                    if newly_created {
                        let _ =
                            provider_variant::delete_in_transaction(database, &variant.id, None);
                    }
                    return Err(format!(
                        "Failed to migrate credential for {}: {}",
                        provider_id, err
                    ));
                }

                // Wajib verifikasi baca ulang sebelum menyentuh kunci lama
                let readback = credentials.get_variant(&variant.id)?;
                if readback.as_deref() != Some(legacy_key.as_str()) {
                    if newly_created {
                        let _ =
                            provider_variant::delete_in_transaction(database, &variant.id, None);
                    }
                    let _ = credentials.delete_variant(&variant.id);
                    return Err(format!(
                        "Credential migration verification failed for {}; preserved original key safely.",
                        provider_id
                    ));
                }
            }

            // Pindahkan metadata non-rahasia (status verified & cache model) jika ada
            let old_verified_key = format!("security.verified.{provider_id}");
            let new_verified_key = format!("security.verified.variant.{}", variant.id);
            if settings::get(database, &new_verified_key)?.is_none() {
                if let Some(v_status) = settings::get(database, &old_verified_key)? {
                    let _ = settings::set(database, &new_verified_key, &v_status);
                }
            }

            let old_cache_key = format!("ai.models_cache.{provider_id}");
            let new_cache_key = format!("ai.models_cache.variant.{}", variant.id);
            if settings::get(database, &new_cache_key)?.is_none() {
                if let Some(cached) = settings::get(database, &old_cache_key)? {
                    let _ = settings::set(database, &new_cache_key, &cached);
                }
            }

            report.migrated_credentials.push(variant.id.clone());
            default_variant_by_provider.insert(provider_id.to_string(), variant.id.clone());

            // Hanya hapus kredensial lama setelah write + verify readback berhasil!
            credentials.delete(provider_id)?;
            report
                .removed_legacy_credentials
                .push(provider_id.to_string());
        } else if let Some(existing_default) = existing_variants
            .iter()
            .find(|v| v.name.eq_ignore_ascii_case(default_name))
        {
            default_variant_by_provider
                .insert(provider_id.to_string(), existing_default.id.clone());
        }
    }

    // Migrasikan referensi `ai.routing` lama (yang belum punya `variant_id`) secara non-destruktif
    if let Some(raw_routing) = settings::get(database, ROUTING_SETTING_KEY)? {
        if let Ok(mut config) = serde_json::from_str::<RoutingConfig>(&raw_routing) {
            let mut routing_changed = false;

            for mode in [
                AIResponseMode::Quick,
                AIResponseMode::Conversation,
                AIResponseMode::Deep,
            ] {
                let mode_label = match mode {
                    AIResponseMode::Quick => "Quick",
                    AIResponseMode::Conversation => "Conversation",
                    AIResponseMode::Deep => "Deep",
                };
                let route = config.get_route_mut(mode);

                // Jangan sentuh rute template yang modelnya masih kosong
                if route.model.trim().is_empty() {
                    continue;
                }

                if route
                    .variant_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .is_none()
                {
                    if let Some(vid) = default_variant_by_provider.get(&route.provider) {
                        route.variant_id = Some(vid.clone());
                        routing_changed = true;
                        report
                            .updated_routing_modes
                            .push(format!("{mode_label}.primary"));
                    } else {
                        // Tidak menebak/mengganti model secara diam-diam jika varian belum jelas
                        report.unmigrated_routing_notices.push(format!(
                            "{} primary ({}) could not be auto-assigned to a variant",
                            mode_label, route.provider
                        ));
                    }
                }

                if let Some(fb_provider) = route.fallback_provider.clone() {
                    if route
                        .fallback_variant_id
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .is_none()
                    {
                        if let Some(fb_vid) = default_variant_by_provider.get(&fb_provider) {
                            route.fallback_variant_id = Some(fb_vid.clone());
                            routing_changed = true;
                            report
                                .updated_routing_modes
                                .push(format!("{mode_label}.fallback"));
                        } else {
                            report.unmigrated_routing_notices.push(format!(
                                "{} fallback ({}) could not be auto-assigned to a variant",
                                mode_label, fb_provider
                            ));
                        }
                    }
                }
            }

            if routing_changed {
                let updated_json = serde_json::to_string(&config)
                    .map_err(|e| format!("Failed to persist migrated routing config: {e}"))?;
                settings::set(database, ROUTING_SETTING_KEY, &updated_json)?;
            }
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::routing::ModelRoute;
    use crate::security::InMemoryCredentialStore;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use uuid::Uuid;

    fn temp_db() -> (Database, PathBuf) {
        let path = std::env::temp_dir().join(format!("aera_v_mig_{}.db", Uuid::new_v4()));
        let db = Database::new(&path).expect("failed to init test db");
        (db, path)
    }

    #[test]
    fn migrates_legacy_credentials_and_routing_idempotently_only_for_configured_providers() {
        let (db, path) = temp_db();
        let creds = InMemoryCredentialStore::new();
        creds.save(PROVIDER_OPENAI, "sk-legacy-oa").unwrap();
        creds.save(PROVIDER_GEMINI, "AIza-legacy-gm").unwrap();
        // TokenMurah NOT configured -> must NOT create TokenMurah Default!

        let legacy_routing = RoutingConfig {
            quick: ModelRoute {
                provider: PROVIDER_OPENAI.to_string(),
                variant_id: None,
                model: "gpt-6-luna".to_string(),
                fallback_provider: Some(PROVIDER_GEMINI.to_string()),
                fallback_variant_id: None,
                fallback_model: Some("gemini-3.5-flash-lite".to_string()),
                attachment_mode: Default::default(),
                attachment_provider: None,
                attachment_variant_id: None,
                attachment_model: None,
            },
            conversation: ModelRoute {
                provider: PROVIDER_GEMINI.to_string(),
                variant_id: None,
                model: "gemini-3.8-flash".to_string(),
                fallback_provider: None,
                fallback_variant_id: None,
                fallback_model: None,
                attachment_mode: Default::default(),
                attachment_provider: None,
                attachment_variant_id: None,
                attachment_model: None,
            },
            deep: ModelRoute {
                provider: PROVIDER_TOKENMURAH.to_string(),
                variant_id: None,
                model: "custom-tm-model".to_string(),
                fallback_provider: None,
                fallback_variant_id: None,
                fallback_model: None,
                attachment_mode: Default::default(),
                attachment_provider: None,
                attachment_variant_id: None,
                attachment_model: None,
            },
        };
        settings::set(
            &db,
            ROUTING_SETTING_KEY,
            &serde_json::to_string(&legacy_routing).unwrap(),
        )
        .unwrap();

        let first = migrate_legacy_provider_credentials(&db, &creds).unwrap();
        assert_eq!(first.created_default_variants.len(), 2);
        assert_eq!(first.removed_legacy_credentials.len(), 2);
        assert_eq!(first.unmigrated_routing_notices.len(), 1); // Deep -> TokenMurah had no key

        let variants = provider_variant::list(&db).unwrap();
        assert_eq!(variants.len(), 2);
        assert!(variants.iter().any(|v| v.name == "OpenAI Default"));
        assert!(variants.iter().any(|v| v.name == "Gemini Default"));
        assert!(
            !variants
                .iter()
                .any(|v| v.provider_id == PROVIDER_TOKENMURAH)
        );

        // Credentials moved to variants & old provider entries cleared after verification
        assert_eq!(creds.get(PROVIDER_OPENAI).unwrap(), None);
        assert_eq!(creds.get(PROVIDER_GEMINI).unwrap(), None);
        let oa_var = variants
            .iter()
            .find(|v| v.provider_id == PROVIDER_OPENAI)
            .unwrap();
        assert_eq!(
            creds.get_variant(&oa_var.id).unwrap().as_deref(),
            Some("sk-legacy-oa")
        );

        // Model IDs in routing preserved; OpenAI & Gemini routes auto-linked to default variants
        let migrated_routing: RoutingConfig =
            serde_json::from_str(&settings::get(&db, ROUTING_SETTING_KEY).unwrap().unwrap())
                .unwrap();
        assert_eq!(migrated_routing.quick.model, "gpt-6-luna");
        assert_eq!(
            migrated_routing.quick.variant_id.as_deref(),
            Some(oa_var.id.as_str())
        );
        assert_eq!(migrated_routing.deep.model, "custom-tm-model");
        assert_eq!(migrated_routing.deep.variant_id, None);

        // Idempotent second run creates ZERO duplicates
        let second = migrate_legacy_provider_credentials(&db, &creds).unwrap();
        assert!(second.created_default_variants.is_empty());
        assert_eq!(provider_variant::list(&db).unwrap().len(), 2);

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn rolls_back_variant_and_preserves_legacy_key_on_migration_failure_then_recovers() {
        struct FlakyVerifyStore {
            inner: InMemoryCredentialStore,
            fail_variant_save: AtomicBool,
        }

        impl CredentialStore for FlakyVerifyStore {
            fn save(&self, provider: &str, api_key: &str) -> Result<(), String> {
                self.inner.save(provider, api_key)
            }
            fn get(&self, provider: &str) -> Result<Option<String>, String> {
                self.inner.get(provider)
            }
            fn delete(&self, provider: &str) -> Result<(), String> {
                self.inner.delete(provider)
            }
            fn save_variant(&self, variant_id: &str, api_key: &str) -> Result<(), String> {
                if self.fail_variant_save.load(Ordering::SeqCst) {
                    return Err("simulated vault write error".to_string());
                }
                self.inner.save_variant(variant_id, api_key)
            }
            fn get_variant(&self, variant_id: &str) -> Result<Option<String>, String> {
                self.inner.get_variant(variant_id)
            }
            fn delete_variant(&self, variant_id: &str) -> Result<(), String> {
                self.inner.delete_variant(variant_id)
            }
            fn save_secret(&self, secret_ref: &str, secret_value: &str) -> Result<(), String> {
                self.inner.save_secret(secret_ref, secret_value)
            }
            fn get_secret(&self, secret_ref: &str) -> Result<Option<String>, String> {
                self.inner.get_secret(secret_ref)
            }
            fn delete_secret(&self, secret_ref: &str) -> Result<(), String> {
                self.inner.delete_secret(secret_ref)
            }
        }

        let (db, path) = temp_db();
        let store = FlakyVerifyStore {
            inner: InMemoryCredentialStore::new(),
            fail_variant_save: AtomicBool::new(true),
        };
        store.save(PROVIDER_TOKENMURAH, "tm-important-key").unwrap();

        // Attempt 1 fails -> legacy key preserved & no orphaned SQLite variant left behind!
        assert!(migrate_legacy_provider_credentials(&db, &store).is_err());
        assert_eq!(
            store.get(PROVIDER_TOKENMURAH).unwrap().as_deref(),
            Some("tm-important-key")
        );
        assert!(provider_variant::list(&db).unwrap().is_empty());

        // Attempt 2 succeeds after vault recovers -> migrates cleanly!
        store.fail_variant_save.store(false, Ordering::SeqCst);
        let recovered = migrate_legacy_provider_credentials(&db, &store).unwrap();
        assert_eq!(recovered.created_default_variants.len(), 1);
        assert_eq!(store.get(PROVIDER_TOKENMURAH).unwrap(), None);
        let tm_var = &provider_variant::list(&db).unwrap()[0];
        assert_eq!(
            store.get_variant(&tm_var.id).unwrap().as_deref(),
            Some("tm-important-key")
        );

        drop(db);
        let _ = std::fs::remove_file(path);
    }
}
