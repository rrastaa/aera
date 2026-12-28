use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::ai::providers::{
    PROVIDER_CUSTOM, PROVIDER_GEMINI, PROVIDER_OPENAI, PROVIDER_TOKENMURAH, ProviderCapabilities,
    SUPPORTED_PROVIDERS, is_supported_provider,
};

/// Representasi model terpadu yang aman dikirim ke frontend.
/// Memisahkan secara tegas `id` internal, `api_model_id` provider, dan `display_name`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelCatalogEntry {
    /// Identifier internal unik AERA (`<provider>:<variant_id>:<api_model_id>` atau `<provider>:<api_model_id>`).
    pub id: String,
    /// ID provider induk pemilik model (`tokenmurah`, `openai`, `gemini`).
    pub provider: String,
    /// ID varian pemilik katalog ini (bila diambil/disesuaikan per varian).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant_id: Option<String>,
    /// Identifier model asli yang dikirim ke endpoint HTTP provider.
    pub api_model_id: String,
    /// Nama tampilan yang ramah bagi pengguna di UI.
    pub display_name: String,
    /// Kapabilitas terverifikasi model pada adapter provider induk.
    pub capabilities: ProviderCapabilities,
    /// Apakah provider/varian pemilik model saat ini sudah dikonfigurasi & aktif.
    pub available: bool,
    /// Apakah ID model terverifikasi oleh kredensial varian ini / katalog resmi.
    pub verified: bool,
    /// Ukuran context window (token) HANYA jika sudah terverifikasi dari dokumentasi resmi.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u32>,
    /// Catatan metadata tambahan yang berdasar fakta.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

struct StaticModelSpec {
    provider: &'static str,
    api_model_id: &'static str,
    display_name: &'static str,
    verified: bool,
    context_window: Option<u32>,
    notes: &'static str,
}

// Katalog statis hanya memuat model yang terverifikasi pada dokumentasi OpenAI & Google Gemini.
// TokenMurah merupakan aggregator dinamis sehingga modelnya diambil langsung dari endpoint `/v1/models`
// (atau dikonfigurasi secara eksplisit oleh pengguna tanpa penebakan statis).
const STATIC_MODELS: &[StaticModelSpec] = &[
    // OpenAI Direct
    StaticModelSpec {
        provider: PROVIDER_OPENAI,
        api_model_id: "gpt-6-luna",
        display_name: "GPT-6 Luna",
        verified: true,
        context_window: None,
        notes: "OpenAI GPT-6 Luna high-efficiency model (uses max_completion_tokens)",
    },
    StaticModelSpec {
        provider: PROVIDER_OPENAI,
        api_model_id: "gpt-6.1-sol",
        display_name: "GPT-6.1 Sol",
        verified: true,
        context_window: None,
        notes: "OpenAI GPT-6.1 Sol deep reasoning model (uses max_completion_tokens)",
    },
    StaticModelSpec {
        provider: PROVIDER_OPENAI,
        api_model_id: "gpt-4.1",
        display_name: "GPT-4.1",
        verified: true,
        context_window: None,
        notes: "OpenAI GPT-4.1 general model",
    },
    StaticModelSpec {
        provider: PROVIDER_OPENAI,
        api_model_id: "gpt-4o",
        display_name: "GPT-4o",
        verified: true,
        context_window: Some(128_000),
        notes: "OpenAI GPT-4o multimodal model (128K context window)",
    },
    StaticModelSpec {
        provider: PROVIDER_OPENAI,
        api_model_id: "gpt-4o-mini",
        display_name: "GPT-4o mini",
        verified: true,
        context_window: Some(128_000),
        notes: "OpenAI GPT-4o mini fast model (128K context window)",
    },
    // Google Gemini Direct
    StaticModelSpec {
        provider: PROVIDER_GEMINI,
        api_model_id: "gemini-3.8-flash",
        display_name: "Gemini 3.8 Flash",
        verified: true,
        context_window: None,
        notes: "Google Gemini 3.8 Flash primary conversational & reasoning model",
    },
    StaticModelSpec {
        provider: PROVIDER_GEMINI,
        api_model_id: "gemini-3.5-flash-lite",
        display_name: "Gemini 3.5 Flash-Lite",
        verified: true,
        context_window: Some(1_048_576),
        notes: "Google Gemini 3.5 Flash-Lite high-speed model (1M context window)",
    },
    StaticModelSpec {
        provider: PROVIDER_GEMINI,
        api_model_id: "gemini-3.6-flash",
        display_name: "Gemini 3.6 Flash",
        verified: true,
        context_window: Some(1_048_576),
        notes: "Google Gemini 3.6 Flash model (1M context window)",
    },
    StaticModelSpec {
        provider: PROVIDER_GEMINI,
        api_model_id: "gemini-2.5-flash-lite",
        display_name: "Gemini 2.5 Flash-Lite",
        verified: true,
        context_window: Some(1_048_576),
        notes: "Google Gemini 2.5 Flash-Lite legacy-compatible model (1M context window)",
    },
];

pub fn format_internal_model_id(provider: &str, api_model_id: &str) -> String {
    format!("{}:{}", provider.trim(), api_model_id.trim())
}

pub fn format_variant_model_id(provider: &str, variant_id: &str, api_model_id: &str) -> String {
    format!(
        "{}:{}:{}",
        provider.trim(),
        variant_id.trim(),
        api_model_id.trim()
    )
}

/// Mengekstrak `(Option<provider_prefix>, api_model_id)` dari input model (mendukung `<provider>:<api_id>` atau `<api_id>`).
pub fn split_model_reference(raw: &str) -> (Option<&str>, &str) {
    let trimmed = raw.trim();
    if let Some((prefix, rest)) = trimmed.split_once(':') {
        if is_supported_provider(prefix) && !rest.trim().is_empty() {
            return (Some(prefix), rest.trim());
        }
    }
    (None, trimmed)
}

/// Mengembalikan kapabilitas per-model (tidak hanya mengasumsikan dari provider induk).
pub fn infer_model_capabilities(provider: &str, api_model_id: &str) -> ProviderCapabilities {
    let id = api_model_id.trim().to_lowercase();

    let is_dedicated_image_gen = id.contains("dall-e")
        || id.contains("imagen")
        || id.contains("gpt-image")
        || id.contains("flux")
        || id.contains("stable-diffusion")
        || id.contains("sdxl")
        || id.contains("image-generation")
        || id.contains("-image-preview");

    // Model embedding / audio / moderation / dedicated image-gen tidak mendukung text chat generatif
    if id.contains("embedding")
        || id.contains("whisper")
        || id.contains("tts")
        || id.contains("moderation")
        || (is_dedicated_image_gen && !id.contains("gemini-2") && !id.contains("gemini-3"))
    {
        return ProviderCapabilities {
            text_generation: false,
            streaming: false,
            cancellation: true,
            system_instruction: false,
            dynamic_model_listing: true,
            vision: false,
            image_input: false,
            document_input: false,
            pdf_input: false,
            structured_output: false,
            tool_calling: false,
            long_context: false,
            image_generation: is_dedicated_image_gen,
        };
    }

    // Google Gemini family (direct or via aggregator)
    if provider == PROVIDER_GEMINI || id.contains("gemini") {
        let is_legacy_text_only = id == "gemini-pro" || id == "gemini-1.0-pro";
        return ProviderCapabilities {
            text_generation: true,
            streaming: true,
            cancellation: true,
            system_instruction: true,
            dynamic_model_listing: true,
            vision: !is_legacy_text_only,
            image_input: !is_legacy_text_only,
            document_input: true,
            pdf_input: !is_legacy_text_only,
            structured_output: true,
            tool_calling: true,
            long_context: !is_legacy_text_only,
            image_generation: id.contains("image"),
        };
    }

    // Anthropic Claude family (via TokenMurah / OpenAI-compatible aggregator)
    if id.contains("claude") {
        let is_claude_3_plus = id.contains("claude-3")
            || id.contains("claude-4")
            || id.contains("sonnet")
            || id.contains("opus")
            || id.contains("haiku");
        return ProviderCapabilities {
            text_generation: true,
            streaming: true,
            cancellation: true,
            system_instruction: true,
            dynamic_model_listing: true,
            vision: is_claude_3_plus,
            image_input: is_claude_3_plus,
            document_input: true,
            pdf_input: is_claude_3_plus,
            structured_output: true,
            tool_calling: is_claude_3_plus,
            long_context: is_claude_3_plus,
            image_generation: false,
        };
    }

    // OpenAI GPT / o-series family
    if provider == PROVIDER_OPENAI
        || id.starts_with("gpt-")
        || id.starts_with("openai/gpt-")
        || id.starts_with("o1")
        || id.starts_with("o3")
        || id.starts_with("o4")
        || id.starts_with("chatgpt-")
    {
        let text_only_openai = id.contains("gpt-3.5")
            || id.contains("o1-mini")
            || id.contains("o1-preview")
            || id.contains("davinci")
            || id.contains("babbage");
        let is_multimodal_openai = !text_only_openai
            && (id.contains("gpt-4o")
                || id.contains("gpt-4.1")
                || id.contains("gpt-4.5")
                || id.contains("gpt-5")
                || id.contains("gpt-6")
                || id.contains("gpt-4-turbo")
                || id.contains("vision")
                || id.starts_with("o1")
                || id.starts_with("o3")
                || id.starts_with("o4")
                || id.starts_with("chatgpt-"));
        let supports_native_pdf = is_multimodal_openai && provider == PROVIDER_OPENAI;

        return ProviderCapabilities {
            text_generation: true,
            streaming: true,
            cancellation: true,
            system_instruction: true,
            dynamic_model_listing: true,
            vision: is_multimodal_openai,
            image_input: is_multimodal_openai,
            document_input: true,
            pdf_input: supports_native_pdf,
            structured_output: !text_only_openai,
            tool_calling: !text_only_openai,
            long_context: is_multimodal_openai,
            image_generation: false,
        };
    }

    // Qwen VL / Omni / QVQ multimodal models
    if id.contains("qwen") {
        let is_qwen_vl = id.contains("vl") || id.contains("omni") || id.contains("multimodal");
        return ProviderCapabilities {
            text_generation: true,
            streaming: true,
            cancellation: true,
            system_instruction: true,
            dynamic_model_listing: true,
            vision: is_qwen_vl,
            image_input: is_qwen_vl,
            document_input: true,
            pdf_input: false,
            structured_output: true,
            tool_calling: true,
            long_context: id.contains("long")
                || id.contains("max")
                || id.contains("plus")
                || is_qwen_vl,
            image_generation: id.contains("image") || id.contains("wanx"),
        };
    }

    // Explicit vision/multimodal markers on other model families (Pixtral, Llama-4, Grok, InternVL, etc.)
    let has_vision_marker = id.contains("vision")
        || id.contains("-vl")
        || id.contains("vl-")
        || id.contains("pixtral")
        || id.contains("llava")
        || id.contains("llama-4")
        || id.contains("omni")
        || id.contains("multimodal")
        || id.contains("grok-2-vision")
        || id.contains("grok-3")
        || id.contains("grok-4");

    let is_long_context = id.contains("128k")
        || id.contains("200k")
        || id.contains("1m")
        || id.contains("long")
        || id.contains("pro")
        || id.contains("llama-4")
        || id.contains("deepseek-v3")
        || id.contains("deepseek-r1");

    ProviderCapabilities {
        text_generation: true,
        streaming: true,
        cancellation: true,
        system_instruction: true,
        dynamic_model_listing: true,
        vision: has_vision_marker,
        image_input: has_vision_marker,
        document_input: true,
        pdf_input: false,
        structured_output: true,
        tool_calling: !id.contains("deepseek-r1"),
        long_context: is_long_context,
        image_generation: false,
    }
}

/// Estimasi kelas biaya relatif model untuk membantu Adaptive Router memilih model ekonomis vs deep.
/// 1 = ekonomis/cepat, 2 = seimbang, 3 = premium/deep.
pub fn infer_model_cost_tier(api_model_id: &str) -> u8 {
    let id = api_model_id.trim().to_lowercase();
    if id.contains("lite")
        || id.contains("mini")
        || id.contains("nano")
        || id.contains("haiku")
        || id.contains("turbo")
        || id.contains("small")
        || id.contains("7b")
        || id.contains("8b")
        || id.contains("luna")
    {
        1
    } else if id.contains("opus")
        || id.contains("pro")
        || id.contains("sol")
        || id.contains("o1")
        || id.contains("o3")
        || id.contains("max")
        || id.contains("reasoner")
        || id.contains("r1")
        || id.contains("sonnet")
    {
        3
    } else {
        2
    }
}

/// Estimasi kedalaman penalaran model (1 = ringan, 2 = seimbang, 3 = mendalam).
pub fn infer_model_reasoning_tier(api_model_id: &str) -> u8 {
    let id = api_model_id.trim().to_lowercase();
    if id.contains("opus")
        || id.contains("sol")
        || id.contains("o3")
        || id.contains("o4")
        || id.contains("pro")
        || id.contains("sonnet")
        || id.contains("r1")
        || id.contains("reasoner")
        || id.contains("max")
        || id.contains("gpt-5")
        || id.contains("gpt-6.1")
    {
        3
    } else if id.contains("flash-lite")
        || id.contains("mini")
        || id.contains("nano")
        || id.contains("haiku")
    {
        1
    } else {
        2
    }
}

/// Mengembalikan daftar model statis terverifikasi untuk suatu provider.
pub fn static_models_for_provider(provider: &str, available: bool) -> Vec<ModelCatalogEntry> {
    STATIC_MODELS
        .iter()
        .filter(|spec| spec.provider == provider)
        .map(|spec| ModelCatalogEntry {
            id: format_internal_model_id(spec.provider, spec.api_model_id),
            provider: spec.provider.to_string(),
            variant_id: None,
            api_model_id: spec.api_model_id.to_string(),
            display_name: spec.display_name.to_string(),
            capabilities: infer_model_capabilities(spec.provider, spec.api_model_id),
            available,
            verified: spec.verified,
            context_window: spec.context_window,
            notes: Some(spec.notes.to_string()),
        })
        .collect()
}

/// Menggabungkan model statis dan hasil listing dinamis dari endpoint resmi provider tanpa duplikasi.
pub fn build_provider_catalog(
    provider: &str,
    dynamic_api_ids: &[String],
    available: bool,
) -> Result<Vec<ModelCatalogEntry>, String> {
    if !is_supported_provider(provider) {
        return Err(format!("Unsupported provider '{}'", provider));
    }

    let mut by_api_id: BTreeMap<String, ModelCatalogEntry> = BTreeMap::new();

    for entry in static_models_for_provider(provider, available) {
        by_api_id.insert(entry.api_model_id.clone(), entry);
    }

    for raw_id in dynamic_api_ids {
        let clean_id = raw_id.trim();
        let clean_id = if provider == PROVIDER_GEMINI {
            clean_id.strip_prefix("models/").unwrap_or(clean_id)
        } else {
            clean_id
        };

        if clean_id.is_empty() {
            continue;
        }

        by_api_id
            .entry(clean_id.to_string())
            .and_modify(|existing| {
                existing.verified = true;
                existing.available = available;
            })
            .or_insert_with(|| ModelCatalogEntry {
                id: format_internal_model_id(provider, clean_id),
                provider: provider.to_string(),
                variant_id: None,
                api_model_id: clean_id.to_string(),
                display_name: humanize_model_display_name(provider, clean_id),
                capabilities: infer_model_capabilities(provider, clean_id),
                available,
                verified: true,
                context_window: None,
                notes: Some(format!("Loaded dynamically from {} API", provider)),
            });
    }

    // Urutkan agar model statis utama muncul lebih dulu, diikuti model dinamis alfabetis
    let static_order: Vec<&str> = STATIC_MODELS
        .iter()
        .filter(|s| s.provider == provider)
        .map(|s| s.api_model_id)
        .collect();

    let mut result: Vec<ModelCatalogEntry> = by_api_id.into_values().collect();
    result.sort_by(|a, b| {
        let pos_a = static_order.iter().position(|id| *id == a.api_model_id);
        let pos_b = static_order.iter().position(|id| *id == b.api_model_id);
        match (pos_a, pos_b) {
            (Some(ia), Some(ib)) => ia.cmp(&ib),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.api_model_id.cmp(&b.api_model_id),
        }
    });

    Ok(result)
}

/// Membangun katalog model khusus untuk satu varian provider.
/// Tidak pernah mengasumsikan semua API key pada provider yang sama memiliki akses ke seluruh model;
/// model hanya ditandai `verified = true` jika benar-benar ditemukan pada hasil `/models` varian ini.
pub fn build_variant_catalog(
    provider: &str,
    variant_id: &str,
    dynamic_api_ids: &[String],
    has_refreshed: bool,
    available: bool,
) -> Result<Vec<ModelCatalogEntry>, String> {
    if !is_supported_provider(provider) {
        return Err(format!("Unsupported provider '{}'", provider));
    }

    let mut by_api_id: BTreeMap<String, ModelCatalogEntry> = BTreeMap::new();

    for mut entry in static_models_for_provider(provider, available) {
        entry.id = format_variant_model_id(provider, variant_id, &entry.api_model_id);
        entry.variant_id = Some(variant_id.to_string());
        entry.verified = false;
        entry.notes = Some(if has_refreshed {
            "Known model ID — not returned in this variant's refreshed model list".to_string()
        } else {
            "Unverified for this variant — click Refresh models to check account access".to_string()
        });
        by_api_id.insert(entry.api_model_id.clone(), entry);
    }

    for raw_id in dynamic_api_ids {
        let clean_id = raw_id.trim();
        let clean_id = if provider == PROVIDER_GEMINI {
            clean_id.strip_prefix("models/").unwrap_or(clean_id)
        } else {
            clean_id
        };

        if clean_id.is_empty() {
            continue;
        }

        by_api_id
            .entry(clean_id.to_string())
            .and_modify(|existing| {
                existing.verified = true;
                existing.available = available;
                existing.notes = Some(format!(
                    "Verified for this variant via {} API model listing",
                    provider
                ));
            })
            .or_insert_with(|| ModelCatalogEntry {
                id: format_variant_model_id(provider, variant_id, clean_id),
                provider: provider.to_string(),
                variant_id: Some(variant_id.to_string()),
                api_model_id: clean_id.to_string(),
                display_name: humanize_model_display_name(provider, clean_id),
                capabilities: infer_model_capabilities(provider, clean_id),
                available,
                verified: true,
                context_window: None,
                notes: Some(format!(
                    "Verified for this variant via {} API model listing",
                    provider
                )),
            });
    }

    let static_order: Vec<&str> = STATIC_MODELS
        .iter()
        .filter(|s| s.provider == provider)
        .map(|s| s.api_model_id)
        .collect();

    let mut result: Vec<ModelCatalogEntry> = by_api_id.into_values().collect();
    result.sort_by(|a, b| {
        match (a.verified, b.verified) {
            (true, false) => return std::cmp::Ordering::Less,
            (false, true) => return std::cmp::Ordering::Greater,
            _ => {}
        }
        let pos_a = static_order.iter().position(|id| *id == a.api_model_id);
        let pos_b = static_order.iter().position(|id| *id == b.api_model_id);
        match (pos_a, pos_b) {
            (Some(ia), Some(ib)) => ia.cmp(&ib),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.api_model_id.cmp(&b.api_model_id),
        }
    });

    Ok(result)
}

/// Mengambil katalog gabungan lintas semua provider yang didukung.
pub fn build_unified_catalog(
    availability_fn: impl Fn(&str) -> bool,
    dynamic_by_provider: &BTreeMap<String, Vec<String>>,
) -> Vec<ModelCatalogEntry> {
    let mut all = Vec::new();
    for provider in SUPPORTED_PROVIDERS {
        let available = availability_fn(provider);
        let dynamic = dynamic_by_provider
            .get(provider)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if let Ok(entries) = build_provider_catalog(provider, dynamic, available) {
            all.extend(entries);
        }
    }
    all
}

/// Memvalidasi dan mengurai referensi model untuk suatu provider tanpa pernah mengganti model secara diam-diam.
/// Jika model tidak ada di katalog statis, tetap diizinkan sebagai model kustom dengan `verified = false`.
pub fn resolve_and_validate_model(
    provider: &str,
    model_reference: &str,
    available: bool,
) -> Result<ModelCatalogEntry, String> {
    if !is_supported_provider(provider) {
        return Err(format!("Provider '{}' tidak didukung", provider));
    }

    let (explicit_provider, api_model_id) = split_model_reference(model_reference);
    if let Some(prefix) = explicit_provider {
        if prefix != provider {
            return Err(format!(
                "Model '{}' milik provider '{}', tidak cocok dengan provider '{}'",
                model_reference, prefix, provider
            ));
        }
    }

    if api_model_id.is_empty() {
        return Err(format!(
            "Model untuk provider '{}' tidak boleh kosong",
            provider
        ));
    }

    // Tolak karakter kontrol atau spasi di dalam API model ID
    if api_model_id
        .chars()
        .any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(format!(
            "Format ID model '{}' pada provider '{}' tidak valid (tidak boleh mengandung spasi)",
            api_model_id, provider
        ));
    }

    if provider == PROVIDER_GEMINI
        && !api_model_id
            .strip_prefix("models/")
            .unwrap_or(api_model_id)
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
    {
        return Err(format!(
            "Format ID model Gemini '{}' tidak valid",
            api_model_id
        ));
    }

    let normalized_api_id = if provider == PROVIDER_GEMINI {
        api_model_id.strip_prefix("models/").unwrap_or(api_model_id)
    } else {
        api_model_id
    };

    if let Some(known) = static_models_for_provider(provider, available)
        .into_iter()
        .find(|m| m.api_model_id == normalized_api_id)
    {
        return Ok(known);
    }

    // Model tidak ada di daftar statis (misalnya model TokenMurah atau custom ID baru):
    // Jangan pernah mengganti ke model lain secara diam-diam; tandai secara jujur sebagai unverified.
    let notes = if provider == PROVIDER_TOKENMURAH || provider == PROVIDER_CUSTOM {
        "Dynamic OpenAI-compatible model (verify availability via Refresh models)"
    } else {
        "Unverified custom model ID — ensure this exact API model ID is enabled on your account"
    };

    Ok(ModelCatalogEntry {
        id: format_internal_model_id(provider, normalized_api_id),
        provider: provider.to_string(),
        variant_id: None,
        api_model_id: normalized_api_id.to_string(),
        display_name: humanize_model_display_name(provider, normalized_api_id),
        capabilities: infer_model_capabilities(provider, normalized_api_id),
        available,
        verified: false,
        context_window: None,
        notes: Some(notes.to_string()),
    })
}

pub fn humanize_model_display_name(provider: &str, api_model_id: &str) -> String {
    if let Some(spec) = STATIC_MODELS
        .iter()
        .find(|s| s.provider == provider && s.api_model_id == api_model_id)
    {
        return spec.display_name.to_string();
    }
    api_model_id.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_internal_id_api_id_and_display_name() {
        let openai_models = static_models_for_provider(PROVIDER_OPENAI, true);
        let luna = openai_models
            .iter()
            .find(|m| m.api_model_id == "gpt-6-luna")
            .expect("gpt-6-luna should exist");

        assert_eq!(luna.id, "openai:gpt-6-luna");
        assert_eq!(luna.api_model_id, "gpt-6-luna");
        assert_eq!(luna.display_name, "GPT-6 Luna");
        assert!(luna.verified);
        assert!(luna.available);
        // Context window untuk gpt-6-luna tidak dikarang
        assert_eq!(luna.context_window, None);

        let gpt4o = openai_models
            .iter()
            .find(|m| m.api_model_id == "gpt-4o")
            .unwrap();
        assert_eq!(gpt4o.context_window, Some(128_000));
    }

    #[test]
    fn merges_dynamic_models_without_duplicates_and_strips_gemini_prefix() {
        let dynamic = vec![
            "models/gemini-3.8-flash".to_string(),
            "models/gemini-custom-exp".to_string(),
        ];
        let catalog = build_provider_catalog(PROVIDER_GEMINI, &dynamic, true).unwrap();

        let flash_count = catalog
            .iter()
            .filter(|m| m.api_model_id == "gemini-3.8-flash")
            .count();
        assert_eq!(flash_count, 1);

        let custom = catalog
            .iter()
            .find(|m| m.api_model_id == "gemini-custom-exp")
            .expect("dynamic model should be added");
        assert_eq!(custom.id, "gemini:gemini-custom-exp");
        assert!(custom.verified);
        assert_eq!(custom.context_window, None);
    }

    #[test]
    fn resolves_unknown_and_fine_tuned_models_as_unverified_without_silent_substitution() {
        // Fine-tuned OpenAI IDs containing ':' (where prefix is not a provider name) remain intact
        let fine_tuned =
            resolve_and_validate_model(PROVIDER_OPENAI, "ft:gpt-4o-custom", false).unwrap();
        assert_eq!(fine_tuned.id, "openai:ft:gpt-4o-custom");
        assert_eq!(fine_tuned.api_model_id, "ft:gpt-4o-custom");
        assert!(!fine_tuned.verified);

        let custom =
            resolve_and_validate_model(PROVIDER_OPENAI, "gpt-custom-preview-2026", false).unwrap();
        assert_eq!(custom.api_model_id, "gpt-custom-preview-2026");
        assert!(!custom.verified);
        assert!(!custom.available);

        // Mismatched provider prefix must fail
        let mismatch = resolve_and_validate_model(PROVIDER_GEMINI, "openai:gpt-6-luna", true);
        assert!(mismatch.is_err());

        // Whitespace in model ID (e.g. passing dashboard label "GPT-6 Luna" instead of API ID) must fail validation
        let label_instead_of_id = resolve_and_validate_model(PROVIDER_OPENAI, "GPT-6 Luna", true);
        assert!(label_instead_of_id.is_err());
    }
}
