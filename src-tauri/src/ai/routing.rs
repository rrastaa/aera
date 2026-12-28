use serde::{Deserialize, Serialize};

use crate::database::repositories::provider_variant::ProviderVariantRecord;

use super::catalog;
use super::providers::{
    AIResponseMode, PROVIDER_GEMINI, PROVIDER_OPENAI, is_supported_provider, provider_display_name,
};

/// Mode pemilihan model saat percakapan menyertakan lampiran file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AttachmentRouteMode {
    #[default]
    Auto,
    Custom,
}

/// Menyimpan konfigurasi provider, varian, dan model utama/cadangan untuk satu mode respons.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRoute {
    /// ID provider utama (`tokenmurah`, `openai`, `gemini`).
    pub provider: String,

    /// ID varian provider utama (UUID). `None` hanya saat rute lama belum dimigrasikan atau baru dibersihkan.
    #[serde(default)]
    pub variant_id: Option<String>,

    /// API model ID utama (misalnya `gpt-6-luna`, `gemini-3.8-flash`).
    pub model: String,

    /// Provider cadangan opsional (`None` berarti tanpa fallback).
    #[serde(default)]
    pub fallback_provider: Option<String>,

    /// ID varian cadangan opsional (UUID).
    #[serde(default)]
    pub fallback_variant_id: Option<String>,

    /// API model ID cadangan opsional.
    #[serde(default)]
    pub fallback_model: Option<String>,

    /// Mode pemilihan model saat ada lampiran (`auto` atau `custom`).
    #[serde(default)]
    pub attachment_mode: AttachmentRouteMode,

    /// Provider preferensi lampiran (hanya digunakan jika `attachment_mode == Custom`).
    #[serde(default)]
    pub attachment_provider: Option<String>,

    /// Varian preferensi lampiran.
    #[serde(default)]
    pub attachment_variant_id: Option<String>,

    /// API model ID preferensi lampiran.
    #[serde(default)]
    pub attachment_model: Option<String>,
}

/// Rute yang telah divalidasi dan dinormalisasi siap dieksekusi oleh AI Gateway.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRoute {
    pub primary_provider: String,
    pub primary_variant_id: Option<String>,
    pub primary_api_model: String,
    /// `(provider_id, variant_id, api_model_id)`
    pub fallback: Option<(String, Option<String>, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutingConfig {
    pub quick: ModelRoute,
    pub conversation: ModelRoute,
    pub deep: ModelRoute,
}

impl RoutingConfig {
    /// Preset multi-provider yang menggunakan API model ID resmi terverifikasi.
    pub fn recommended_defaults() -> Self {
        Self {
            quick: ModelRoute {
                provider: PROVIDER_OPENAI.to_string(),
                variant_id: None,
                model: "gpt-6-luna".to_string(),
                fallback_provider: Some(PROVIDER_GEMINI.to_string()),
                fallback_variant_id: None,
                fallback_model: Some("gemini-3.5-flash-lite".to_string()),
                attachment_mode: AttachmentRouteMode::Auto,
                attachment_provider: None,
                attachment_variant_id: None,
                attachment_model: None,
            },
            conversation: ModelRoute {
                provider: PROVIDER_GEMINI.to_string(),
                variant_id: None,
                model: "gemini-3.8-flash".to_string(),
                fallback_provider: Some(PROVIDER_OPENAI.to_string()),
                fallback_variant_id: None,
                fallback_model: Some("gpt-6-luna".to_string()),
                attachment_mode: AttachmentRouteMode::Auto,
                attachment_provider: None,
                attachment_variant_id: None,
                attachment_model: None,
            },
            deep: ModelRoute {
                provider: PROVIDER_OPENAI.to_string(),
                variant_id: None,
                model: "gpt-6.1-sol".to_string(),
                fallback_provider: Some(PROVIDER_GEMINI.to_string()),
                fallback_variant_id: None,
                fallback_model: Some("gemini-3.8-flash".to_string()),
                attachment_mode: AttachmentRouteMode::Auto,
                attachment_provider: None,
                attachment_variant_id: None,
                attachment_model: None,
            },
        }
    }

    pub fn get_route(&self, mode: AIResponseMode) -> &ModelRoute {
        match mode {
            AIResponseMode::Quick => &self.quick,
            AIResponseMode::Conversation => &self.conversation,
            AIResponseMode::Deep => &self.deep,
        }
    }

    pub fn get_route_mut(&mut self, mode: AIResponseMode) -> &mut ModelRoute {
        match mode {
            AIResponseMode::Quick => &mut self.quick,
            AIResponseMode::Conversation => &mut self.conversation,
            AIResponseMode::Deep => &mut self.deep,
        }
    }

    /// Menghapus referensi ke varian yang dihapus tanpa mengubah model ID secara diam-diam.
    /// Mengembalikan `true` jika ada bagian konfigurasi yang berubah.
    pub fn clear_variant_references(&mut self, deleted_variant_id: &str) -> bool {
        let mut changed = false;
        for mode in [
            AIResponseMode::Quick,
            AIResponseMode::Conversation,
            AIResponseMode::Deep,
        ] {
            let route = self.get_route_mut(mode);
            if route.variant_id.as_deref() == Some(deleted_variant_id) {
                route.variant_id = None;
                changed = true;
            }
            if route.fallback_variant_id.as_deref() == Some(deleted_variant_id) {
                route.fallback_provider = None;
                route.fallback_variant_id = None;
                route.fallback_model = None;
                changed = true;
            }
            if route.attachment_variant_id.as_deref() == Some(deleted_variant_id) {
                route.attachment_mode = AttachmentRouteMode::Auto;
                route.attachment_provider = None;
                route.attachment_variant_id = None;
                route.attachment_model = None;
                changed = true;
            }
        }
        changed
    }

    /// Memeriksa mode mana saja yang mereferensikan `variant_id` (sebagai `"primary"` atau `"fallback"`).
    pub fn affected_modes_for_variant(
        &self,
        variant_id: &str,
    ) -> Vec<(&'static str, &'static str)> {
        let mut affected = Vec::new();
        for (label, route) in [
            ("Quick", &self.quick),
            ("Conversation", &self.conversation),
            ("Deep", &self.deep),
        ] {
            if route.variant_id.as_deref() == Some(variant_id) {
                affected.push((label, "primary"));
            }
            if route.fallback_variant_id.as_deref() == Some(variant_id) {
                affected.push((label, "fallback"));
            }
            if route.attachment_variant_id.as_deref() == Some(variant_id) {
                affected.push((label, "attachment"));
            }
        }
        affected
    }

    /// Memvalidasi struktur rute, provider (`tokenmurah`, `openai`, `gemini`), dan format model ID.
    #[allow(dead_code)]
    pub fn validate(&self) -> Result<(), String> {
        let _ = self.normalized()?;
        Ok(())
    }

    /// Memvalidasi serta menormalisasi seluruh provider, varian, & API model ID pada konfigurasi.
    pub fn normalized(&self) -> Result<Self, String> {
        fn clean_opt(value: &Option<String>) -> Option<String> {
            value
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        }

        fn normalize_route(mode_label: &str, route: &ModelRoute) -> Result<ModelRoute, String> {
            let primary_provider = route.provider.trim();
            if !is_supported_provider(primary_provider) {
                return Err(format!(
                    "Primary provider '{}' in {} mode is not supported.",
                    route.provider, mode_label
                ));
            }

            if route.model.trim().is_empty() {
                return Err(format!(
                    "Primary model for {} mode has not been selected.",
                    mode_label
                ));
            }

            let resolved_primary =
                catalog::resolve_and_validate_model(primary_provider, &route.model, true)
                    .map_err(|err| format!("{} mode: {}", mode_label, err))?;

            let primary_variant = clean_opt(&route.variant_id);

            let clean_fb_provider = clean_opt(&route.fallback_provider);
            let clean_fb_variant = clean_opt(&route.fallback_variant_id);
            let clean_fb_model = clean_opt(&route.fallback_model);

            let (fallback_provider, fallback_variant_id, fallback_model) = match (
                clean_fb_provider,
                clean_fb_model,
            ) {
                (None, None) if clean_fb_variant.is_none() => (None, None, None),
                (Some(fb_provider_trimmed), Some(fb_model_trimmed)) => {
                    if !is_supported_provider(&fb_provider_trimmed) {
                        return Err(format!(
                            "Fallback provider '{}' in {} mode is not supported.",
                            fb_provider_trimmed, mode_label
                        ));
                    }

                    let resolved_fallback = catalog::resolve_and_validate_model(
                        &fb_provider_trimmed,
                        &fb_model_trimmed,
                        true,
                    )
                    .map_err(|err| format!("{} fallback: {}", mode_label, err))?;

                    let same_variant = match (&primary_variant, &clean_fb_variant) {
                        (Some(pv), Some(fv)) => pv == fv,
                        (None, None) => true,
                        _ => false,
                    };

                    if fb_provider_trimmed == primary_provider
                        && same_variant
                        && resolved_fallback.api_model_id == resolved_primary.api_model_id
                    {
                        return Err(format!(
                            "Fallback in {} mode cannot use the exact same provider, variant, and model as primary.",
                            mode_label
                        ));
                    }

                    (
                        Some(fb_provider_trimmed),
                        clean_fb_variant,
                        Some(resolved_fallback.api_model_id),
                    )
                }
                _ => {
                    return Err(format!(
                        "Fallback configuration in {} mode is incomplete (choose fallback provider, variant, and model, or clear fallback).",
                        mode_label
                    ));
                }
            };

            let (attachment_mode, attachment_provider, attachment_variant_id, attachment_model) =
                match route.attachment_mode {
                    AttachmentRouteMode::Auto => (AttachmentRouteMode::Auto, None, None, None),
                    AttachmentRouteMode::Custom => {
                        let att_provider = clean_opt(&route.attachment_provider);
                        let att_variant = clean_opt(&route.attachment_variant_id);
                        let att_model = clean_opt(&route.attachment_model);
                        match (att_provider, att_model) {
                            (Some(p), Some(m)) => {
                                if !is_supported_provider(&p) {
                                    return Err(format!(
                                        "Attachment provider '{}' in {} mode is not supported.",
                                        p, mode_label
                                    ));
                                }
                                let resolved_att =
                                    catalog::resolve_and_validate_model(&p, &m, true).map_err(
                                        |err| format!("{} attachment model: {}", mode_label, err),
                                    )?;
                                (
                                    AttachmentRouteMode::Custom,
                                    Some(p),
                                    att_variant,
                                    Some(resolved_att.api_model_id),
                                )
                            }
                            _ => {
                                return Err(format!(
                                    "Attachment model configuration in {} mode is incomplete (choose provider, variant, and model, or switch to Auto Select).",
                                    mode_label
                                ));
                            }
                        }
                    }
                };

            Ok(ModelRoute {
                provider: primary_provider.to_string(),
                variant_id: primary_variant,
                model: resolved_primary.api_model_id,
                fallback_provider,
                fallback_variant_id,
                fallback_model,
                attachment_mode,
                attachment_provider,
                attachment_variant_id,
                attachment_model,
            })
        }

        Ok(Self {
            quick: normalize_route("Quick", &self.quick)?,
            conversation: normalize_route("Conversation", &self.conversation)?,
            deep: normalize_route("Deep", &self.deep)?,
        })
    }

    /// Validasi ketat konfigurasi routing dengan pemeriksaan penuh eksistensi varian, kepemilikan provider,
    /// status aktif (`enabled`), serta ketersediaan kredensial API key.
    pub fn validate_with_variants(
        &self,
        get_variant: impl Fn(&str) -> Option<ProviderVariantRecord>,
        has_variant_credential: impl Fn(&str) -> bool,
    ) -> Result<Self, String> {
        let normalized = self.normalized()?;

        let routes = [
            ("Quick", &normalized.quick),
            ("Conversation", &normalized.conversation),
            ("Deep", &normalized.deep),
        ];

        for (mode_label, route) in routes {
            let primary_vid = route.variant_id.as_deref().ok_or_else(|| {
                format!(
                    "Primary variant for {} mode ({}) has not been selected.",
                    mode_label,
                    provider_display_name(&route.provider)
                )
            })?;

            let primary_variant = get_variant(primary_vid).ok_or_else(|| {
                format!(
                    "Primary variant '{}' selected in {} mode no longer exists.",
                    primary_vid, mode_label
                )
            })?;

            if primary_variant.provider_id != route.provider {
                return Err(format!(
                    "Variant '{}' belongs to {} and cannot be routed under {}.",
                    primary_variant.name,
                    provider_display_name(&primary_variant.provider_id),
                    provider_display_name(&route.provider)
                ));
            }

            if !primary_variant.enabled {
                return Err(format!(
                    "Primary variant '{}' in {} mode is disabled. Enable it or select another variant.",
                    primary_variant.name, mode_label
                ));
            }

            if !has_variant_credential(&primary_variant.id) {
                return Err(format!(
                    "Primary variant '{}' in {} mode has no API key configured.",
                    primary_variant.name, mode_label
                ));
            }

            if let Some(fb_provider) = &route.fallback_provider {
                let fb_vid = route.fallback_variant_id.as_deref().ok_or_else(|| {
                    format!(
                        "Fallback variant for {} mode ({}) has not been selected.",
                        mode_label,
                        provider_display_name(fb_provider)
                    )
                })?;

                let fb_variant = get_variant(fb_vid).ok_or_else(|| {
                    format!(
                        "Fallback variant '{}' selected in {} mode no longer exists.",
                        fb_vid, mode_label
                    )
                })?;

                if fb_variant.provider_id != *fb_provider {
                    return Err(format!(
                        "Fallback variant '{}' belongs to {} and cannot be routed under {}.",
                        fb_variant.name,
                        provider_display_name(&fb_variant.provider_id),
                        provider_display_name(fb_provider)
                    ));
                }

                if !fb_variant.enabled {
                    return Err(format!(
                        "Fallback variant '{}' in {} mode is disabled. Enable it or clear the fallback.",
                        fb_variant.name, mode_label
                    ));
                }

                if !has_variant_credential(&fb_variant.id) {
                    return Err(format!(
                        "Fallback variant '{}' in {} mode has no API key configured.",
                        fb_variant.name, mode_label
                    ));
                }
            }

            if route.attachment_mode == AttachmentRouteMode::Custom {
                let att_provider = route.attachment_provider.as_deref().ok_or_else(|| {
                    format!(
                        "Attachment provider for {} mode has not been selected.",
                        mode_label
                    )
                })?;
                let att_vid = route.attachment_variant_id.as_deref().ok_or_else(|| {
                    format!(
                        "Attachment variant for {} mode ({}) has not been selected.",
                        mode_label,
                        provider_display_name(att_provider)
                    )
                })?;
                let att_variant = get_variant(att_vid).ok_or_else(|| {
                    format!(
                        "Attachment variant '{}' selected in {} mode no longer exists.",
                        att_vid, mode_label
                    )
                })?;
                if att_variant.provider_id != att_provider {
                    return Err(format!(
                        "Attachment variant '{}' belongs to {} and cannot be routed under {}.",
                        att_variant.name,
                        provider_display_name(&att_variant.provider_id),
                        provider_display_name(att_provider)
                    ));
                }
                if !att_variant.enabled {
                    return Err(format!(
                        "Attachment variant '{}' in {} mode is disabled. Enable it or switch attachment routing to Auto Select.",
                        att_variant.name, mode_label
                    ));
                }
                if !has_variant_credential(&att_variant.id) {
                    return Err(format!(
                        "Attachment variant '{}' in {} mode has no API key configured.",
                        att_variant.name, mode_label
                    ));
                }
            }
        }

        Ok(normalized)
    }

    /// Memvalidasi rute pada mode tertentu dan mengurai `(provider, variant_id, model)` siap eksekusi.
    pub fn resolve_for_mode_with_variants(
        &self,
        mode: AIResponseMode,
        get_variant: impl Fn(&str) -> Option<ProviderVariantRecord>,
        has_variant_credential: impl Fn(&str) -> bool,
    ) -> Result<ResolvedRoute, String> {
        let normalized = self.normalized()?;
        let route = normalized.get_route(mode);
        let primary_provider = route.provider.clone();

        let primary_vid = route.variant_id.as_deref().ok_or_else(|| {
            format!(
                "No provider variant selected for {:?} mode ({}). Configure a variant and assign it in Settings → Model Routing.",
                mode,
                provider_display_name(&primary_provider)
            )
        })?;

        let primary_variant = get_variant(primary_vid).ok_or_else(|| {
            format!(
                "Selected primary variant for {:?} mode no longer exists. Update Model Routing in Settings.",
                mode
            )
        })?;

        if primary_variant.provider_id != primary_provider {
            return Err(format!(
                "Variant '{}' belongs to {} rather than {}. Update Model Routing in Settings.",
                primary_variant.name,
                provider_display_name(&primary_variant.provider_id),
                provider_display_name(&primary_provider)
            ));
        }

        if !primary_variant.enabled {
            return Err(format!(
                "Primary variant '{}' for {:?} mode is disabled. Enable it or select an active variant in Settings.",
                primary_variant.name, mode
            ));
        }

        if !has_variant_credential(&primary_variant.id) {
            return Err(format!(
                "Primary variant '{}' ({}) has no API key configured. Add its API key in Settings.",
                primary_variant.name,
                provider_display_name(&primary_provider)
            ));
        }

        let fallback = match (
            &route.fallback_provider,
            &route.fallback_variant_id,
            &route.fallback_model,
        ) {
            (Some(fb_provider), Some(fb_vid), Some(fb_model)) => {
                if let Some(fb_variant) = get_variant(fb_vid) {
                    if fb_variant.provider_id == *fb_provider
                        && fb_variant.enabled
                        && has_variant_credential(&fb_variant.id)
                    {
                        Some((fb_provider.clone(), Some(fb_variant.id), fb_model.clone()))
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
            _ => None,
        };

        Ok(ResolvedRoute {
            primary_provider,
            primary_variant_id: Some(primary_variant.id),
            primary_api_model: route.model.clone(),
            fallback,
        })
    }

    /// Kompatibilitas mundur untuk pengujian unit tanpa tabel `provider_variants`.
    #[allow(dead_code)]
    pub fn validate_with_credentials(
        &self,
        has_credential: impl Fn(&str) -> bool,
    ) -> Result<(), String> {
        let normalized = self.normalized()?;

        let routes = [
            ("Quick", &normalized.quick),
            ("Conversation", &normalized.conversation),
            ("Deep", &normalized.deep),
        ];

        for (mode_label, route) in routes {
            let primary = route.provider.trim();
            if !has_credential(primary) {
                return Err(format!(
                    "Primary provider '{}' in {} mode is not configured. Save its API key in Settings first.",
                    provider_display_name(primary),
                    mode_label
                ));
            }

            if let Some(fb_provider) = &route.fallback_provider {
                let fb = fb_provider.trim();
                if !has_credential(fb) {
                    return Err(format!(
                        "Fallback provider '{}' in {} mode is not configured. Save its API key or clear the fallback.",
                        provider_display_name(fb),
                        mode_label
                    ));
                }
            }
        }

        Ok(())
    }

    /// Kompatibilitas mundur untuk pengujian unit berbasis provider-level tanpa varian.
    #[allow(dead_code)]
    pub fn resolve_for_mode(
        &self,
        mode: AIResponseMode,
        is_provider_available: impl Fn(&str) -> bool,
    ) -> Result<ResolvedRoute, String> {
        let normalized = self.normalized()?;

        let route = normalized.get_route(mode);
        let primary_provider = route.provider.clone();

        if !is_provider_available(&primary_provider) {
            return Err(format!(
                "Provider '{}' for {:?} mode is not configured. Add its API key in Settings.",
                provider_display_name(&primary_provider),
                mode
            ));
        }

        let fallback = match (&route.fallback_provider, &route.fallback_model) {
            (Some(fb_provider), Some(fb_model)) => {
                if is_provider_available(fb_provider) {
                    Some((
                        fb_provider.clone(),
                        route.fallback_variant_id.clone(),
                        fb_model.clone(),
                    ))
                } else {
                    None
                }
            }
            _ => None,
        };

        Ok(ResolvedRoute {
            primary_provider,
            primary_variant_id: route.variant_id.clone(),
            primary_api_model: route.model.clone(),
            fallback,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_variant(id: &str, provider_id: &str, name: &str, enabled: bool) -> ProviderVariantRecord {
        ProviderVariantRecord {
            id: id.to_string(),
            provider_id: provider_id.to_string(),
            name: name.to_string(),
            description: None,
            base_url: None,
            enabled,
            created_at: "2026-12-05T00:00:00Z".to_string(),
            updated_at: "2026-12-05T00:00:00Z".to_string(),
        }
    }

    fn valid_config() -> RoutingConfig {
        RoutingConfig::recommended_defaults()
    }

    #[test]
    fn recommended_multi_provider_defaults_are_valid() {
        let config = valid_config();
        assert!(config.validate().is_ok());
        assert_eq!(config.quick.provider, "openai");
        assert_eq!(config.quick.model, "gpt-6-luna");
        assert_eq!(config.quick.fallback_provider.as_deref(), Some("gemini"));
        assert_eq!(
            config.quick.fallback_model.as_deref(),
            Some("gemini-3.5-flash-lite")
        );
        assert_eq!(config.conversation.provider, "gemini");
        assert_eq!(config.conversation.model, "gemini-3.8-flash");
        assert_eq!(config.deep.provider, "openai");
        assert_eq!(config.deep.model, "gpt-6.1-sol");
    }

    #[test]
    fn accepts_all_three_providers_and_rejects_claude_or_unknown() {
        let mut config = valid_config();
        config.quick.provider = "tokenmurah".to_string();
        config.quick.model = "gpt-4o-mini".to_string();
        assert!(config.validate().is_ok());

        config.deep.provider = "claude".to_string();
        assert!(config.validate().is_err());

        config.deep.provider = "unknown".to_string();
        assert!(config.validate().is_err());
    }

    #[test]
    fn rejects_empty_or_whitespace_model_or_unverified_dashboard_label_with_spaces() {
        let mut config = valid_config();
        config.quick.model = "".to_string();
        assert!(config.validate().is_err());

        config.quick.model = "   ".to_string();
        assert!(config.validate().is_err());

        config.quick.model = "GPT-6 Luna".to_string();
        assert!(config.validate().is_err());
    }

    #[test]
    fn rejects_identical_same_variant_fallback_but_allows_fallback_to_different_variant() {
        let v_a = mk_variant("v-a", "tokenmurah", "TokenMurah Cheap", true);
        let v_b = mk_variant("v-b", "tokenmurah", "TokenMurah Performance", true);
        let v_disabled = mk_variant("v-dis", "gemini", "Gemini Backup", false);

        let mut same = valid_config();
        same.quick = ModelRoute {
            provider: "tokenmurah".to_string(),
            variant_id: Some(v_a.id.clone()),
            model: "gpt-4o-mini".to_string(),
            fallback_provider: Some("tokenmurah".to_string()),
            fallback_variant_id: Some(v_a.id.clone()),
            fallback_model: Some("gpt-4o-mini".to_string()),
            attachment_mode: AttachmentRouteMode::Auto,
            attachment_provider: None,
            attachment_variant_id: None,
            attachment_model: None,
        };
        assert!(same.validate().is_err());

        // Falling back to a different variant (different API key) under the same provider IS valid
        let mut diff_variant = valid_config();
        diff_variant.quick = ModelRoute {
            provider: "tokenmurah".to_string(),
            variant_id: Some(v_a.id.clone()),
            model: "gpt-4o-mini".to_string(),
            fallback_provider: Some("tokenmurah".to_string()),
            fallback_variant_id: Some(v_b.id.clone()),
            fallback_model: Some("gpt-4o-mini".to_string()),
            attachment_mode: AttachmentRouteMode::Auto,
            attachment_provider: None,
            attachment_variant_id: None,
            attachment_model: None,
        };
        diff_variant.conversation.variant_id = Some(v_disabled.id.clone());
        diff_variant.conversation.provider = "gemini".to_string();

        // Disabled variant must be rejected during validation
        let variants = [v_a.clone(), v_b.clone(), v_disabled.clone()];
        let get_v = |id: &str| variants.iter().find(|v| v.id == id).cloned();
        assert!(
            diff_variant
                .validate_with_variants(get_v, |_| true)
                .is_err()
        );

        // Missing credential must also be rejected
        diff_variant.conversation = ModelRoute {
            provider: "tokenmurah".to_string(),
            variant_id: Some(v_b.id.clone()),
            model: "gpt-4o-mini".to_string(),
            fallback_provider: None,
            fallback_variant_id: None,
            fallback_model: None,
            attachment_mode: AttachmentRouteMode::Auto,
            attachment_provider: None,
            attachment_variant_id: None,
            attachment_model: None,
        };
        diff_variant.deep = diff_variant.conversation.clone();
        assert!(
            diff_variant
                .validate_with_variants(get_v, |vid| vid == "v-a")
                .is_err()
        );
        assert!(diff_variant.validate_with_variants(get_v, |_| true).is_ok());
    }

    #[test]
    fn resolves_variant_routes_and_rejects_mismatched_disabled_or_unconfigured_variants() {
        let oa_personal = mk_variant("oa-1", "openai", "OpenAI Personal", true);
        let oa_disabled = mk_variant("oa-dis", "openai", "OpenAI Disabled", false);
        let gm_main = mk_variant("gm-1", "gemini", "Gemini Main", true);
        let variants = [oa_personal.clone(), oa_disabled.clone(), gm_main.clone()];
        let lookup = |id: &str| variants.iter().find(|v| v.id == id).cloned();

        let mut cfg = valid_config();
        cfg.quick.variant_id = Some("oa-1".to_string());
        cfg.quick.fallback_variant_id = Some("gm-1".to_string());

        let ok = cfg
            .resolve_for_mode_with_variants(AIResponseMode::Quick, lookup, |vid| {
                vid == "oa-1" || vid == "gm-1"
            })
            .unwrap();
        assert_eq!(ok.primary_variant_id.as_deref(), Some("oa-1"));
        assert_eq!(ok.primary_api_model, "gpt-6-luna");
        assert_eq!(
            ok.fallback,
            Some((
                "gemini".to_string(),
                Some("gm-1".to_string()),
                "gemini-3.5-flash-lite".to_string()
            ))
        );

        // Disabled primary variant -> explicit error
        cfg.quick.variant_id = Some("oa-dis".to_string());
        assert!(
            cfg.resolve_for_mode_with_variants(AIResponseMode::Quick, lookup, |_| true)
                .unwrap_err()
                .contains("disabled")
        );

        // Provider mismatch (OpenAI route pointing to Gemini variant) -> explicit error
        cfg.quick.variant_id = Some("gm-1".to_string());
        assert!(
            cfg.resolve_for_mode_with_variants(AIResponseMode::Quick, lookup, |_| true)
                .unwrap_err()
                .contains("belongs to")
        );

        // Missing credential on primary variant -> explicit error
        cfg.quick.variant_id = Some("oa-1".to_string());
        assert!(
            cfg.resolve_for_mode_with_variants(AIResponseMode::Quick, lookup, |_| false)
                .unwrap_err()
                .contains("no API key")
        );
    }
}
