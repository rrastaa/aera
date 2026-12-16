use std::path::Path;
use std::time::Duration;

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::ai::catalog;
use crate::ai::gateway::TOKENMURAH_DEFAULT_BASE_URL;
use crate::ai::providers::adapters::{
    gemini::GEMINI_DEFAULT_BASE_URL, openai::OPENAI_DEFAULT_BASE_URL,
};
use crate::ai::providers::{PROVIDER_GEMINI, PROVIDER_OPENAI, PROVIDER_TOKENMURAH};
use crate::database::Database;
use crate::database::repositories::{
    files::{self as file_repo, FileRecord},
    provider_variant::{self, ProviderVariantRecord},
    settings,
};
use crate::files::storage;
use crate::security::CredentialStore;

pub const IMAGE_GEN_SETTINGS_KEY: &str = "image_gen.config";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageGenSettings {
    #[serde(default = "default_image_gen_mode")]
    pub mode: String, // "auto" | "custom"
    #[serde(default)]
    pub provider: String, // "openai" | "gemini" | "tokenmurah"
    #[serde(default)]
    pub variant_id: Option<String>,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub custom_model: String,
    #[serde(default = "default_true")]
    pub auto_fallback: bool,
    #[serde(default = "default_aspect_ratio_setting")]
    pub default_aspect_ratio: String, // "auto" | "1:1" | "16:9" | "9:16" | "4:3" | "3:4"
}

fn default_image_gen_mode() -> String {
    "auto".to_string()
}

fn default_true() -> bool {
    true
}

fn default_aspect_ratio_setting() -> String {
    "auto".to_string()
}

impl Default for ImageGenSettings {
    fn default() -> Self {
        Self {
            mode: default_image_gen_mode(),
            provider: PROVIDER_OPENAI.to_string(),
            variant_id: None,
            model: String::new(),
            custom_model: String::new(),
            auto_fallback: true,
            default_aspect_ratio: default_aspect_ratio_setting(),
        }
    }
}

fn load_image_gen_settings(db: &Database) -> ImageGenSettings {
    settings::get(db, IMAGE_GEN_SETTINGS_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<ImageGenSettings>(&raw).ok())
        .unwrap_or_default()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageGenerationSpec {
    pub prompt: String,
    #[serde(default)]
    pub aspect_ratio: Option<String>, // "1:1" | "16:9" | "9:16" | "4:3" | "3:4"
    #[serde(default)]
    pub style: Option<String>,
    #[serde(default)]
    pub filename: Option<String>,
    /// Optional explicit provider ("openai" | "gemini" | "tokenmurah")
    #[serde(default)]
    pub provider: Option<String>,
    /// Optional explicit model override
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageGenerationOutcome {
    pub file: FileRecord,
    pub job_id: String,
    pub provider_used: String,
    pub model_used: String,
    pub revised_prompt: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ImageEndpointResult {
    pub bytes: Vec<u8>,
    pub extension: String, // "png" | "jpg" | "webp"
    pub revised_prompt: Option<String>,
}

#[derive(Debug, Clone)]
struct ResolvedImageTarget {
    provider_id: String,
    variant_id: String,
    api_key: String,
    model_id: String,
    base_url: String,
}

fn load_cached_variant_models(db: &Database, variant_id: &str) -> Vec<String> {
    let key = format!("ai.models_cache.variant.{variant_id}");
    settings::get(db, &key)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .unwrap_or_default()
}

fn pick_image_model_for_provider(provider_id: &str, cached_models: &[String]) -> Option<String> {
    let discovered: Vec<&String> = cached_models
        .iter()
        .filter(|m| catalog::infer_model_capabilities(provider_id, m).image_generation)
        .collect();

    match provider_id {
        PROVIDER_OPENAI => {
            // Prefer gpt-image-1, then dall-e-3, then any discovered image model
            for preferred in ["gpt-image-1", "dall-e-3", "dall-e-2"] {
                if let Some(found) = discovered
                    .iter()
                    .find(|m| m.eq_ignore_ascii_case(preferred))
                {
                    return Some((*found).clone());
                }
            }
            if let Some(first) = discovered.first() {
                return Some((*first).clone());
            }
            Some("gpt-image-1".to_string())
        }
        PROVIDER_GEMINI => {
            for kw in [
                "imagen-4",
                "imagen-3",
                "gemini-2.5-flash-image",
                "gemini-2.0-flash-exp-image-generation",
                "image",
            ] {
                if let Some(found) = discovered.iter().find(|m| m.to_lowercase().contains(kw)) {
                    return Some((*found).clone());
                }
            }
            if let Some(first) = discovered.first() {
                return Some((*first).clone());
            }
            Some("gemini-2.0-flash-exp-image-generation".to_string())
        }
        PROVIDER_TOKENMURAH => {
            for kw in ["gpt-image", "flux", "dall-e-3", "imagen", "sdxl", "image"] {
                if let Some(found) = discovered.iter().find(|m| m.to_lowercase().contains(kw)) {
                    return Some((*found).clone());
                }
            }
            discovered.first().map(|m| (*m).clone())
        }
        _ => None,
    }
}

fn resolve_image_targets(
    db: &Database,
    credentials: &dyn CredentialStore,
    preferred_provider: Option<&str>,
    preferred_variant_id: Option<&str>,
    preferred_model: Option<&str>,
    allow_fallback: bool,
) -> Result<Vec<ResolvedImageTarget>, String> {
    let variants: Vec<ProviderVariantRecord> = provider_variant::list(db)?;
    let mut active: Vec<ProviderVariantRecord> = variants
        .into_iter()
        .filter(|v| v.enabled && credentials.has_variant(&v.id).unwrap_or(false))
        .collect();

    if active.is_empty() {
        return Err(
            "No active AI provider with an API key is configured. Add an OpenAI, Gemini, or TokenMurah key in Settings → AI Providers & API Keys to generate images.".to_string()
        );
    }

    // Order variants: exact preferred variant first, then preferred provider, then OpenAI -> Gemini -> TokenMurah
    active.sort_by_key(|v| {
        if let Some(pref_var) = preferred_variant_id {
            if v.id == pref_var {
                return 0;
            }
        }
        if let Some(pref) = preferred_provider {
            if v.provider_id.eq_ignore_ascii_case(pref) {
                return 1;
            }
        }
        match v.provider_id.as_str() {
            PROVIDER_OPENAI => 2,
            PROVIDER_GEMINI => 3,
            PROVIDER_TOKENMURAH => 4,
            _ => 5,
        }
    });

    let mut targets = Vec::new();
    for var in active {
        let Ok(Some(api_key)) = credentials.get_variant(&var.id) else {
            continue;
        };
        let is_preferred_variant = preferred_variant_id
            .map(|id| id == var.id)
            .unwrap_or_else(|| {
                preferred_provider
                    .map(|p| p.eq_ignore_ascii_case(&var.provider_id))
                    .unwrap_or(false)
            });

        if !allow_fallback && (preferred_provider.is_some() || preferred_variant_id.is_some()) && !is_preferred_variant {
            continue;
        }

        let cached = load_cached_variant_models(db, &var.id);
        let model_id = if let Some(explicit_model) =
            preferred_model.map(str::trim).filter(|s| !s.is_empty())
        {
            if is_preferred_variant
                || (preferred_provider.is_none() && preferred_variant_id.is_none())
            {
                explicit_model.to_string()
            } else {
                match pick_image_model_for_provider(&var.provider_id, &cached) {
                    Some(m) => m,
                    None => continue,
                }
            }
        } else {
            match pick_image_model_for_provider(&var.provider_id, &cached) {
                Some(m) => m,
                None => continue,
            }
        };

        let base_url = match var.provider_id.as_str() {
            PROVIDER_OPENAI => OPENAI_DEFAULT_BASE_URL.to_string(),
            PROVIDER_GEMINI => GEMINI_DEFAULT_BASE_URL.to_string(),
            PROVIDER_TOKENMURAH => TOKENMURAH_DEFAULT_BASE_URL.to_string(),
            _ => continue,
        };

        targets.push(ResolvedImageTarget {
            provider_id: var.provider_id,
            variant_id: var.id,
            api_key,
            model_id,
            base_url,
        });

        if !allow_fallback && is_preferred_variant {
            break;
        }
    }

    if targets.is_empty() {
        return Err(
            "None of your active provider variants expose an image generation model. Configure an OpenAI, Google Gemini, or TokenMurah variant with an image model (e.g., gpt-image-1, dall-e-3, imagen, or flux).".to_string()
        );
    }

    Ok(targets)
}

fn openai_size_for_aspect(aspect_ratio: Option<&str>, model_id: &str) -> &'static str {
    let is_gpt_image = model_id.to_lowercase().contains("gpt-image");
    match aspect_ratio.unwrap_or("1:1").trim() {
        "16:9" | "4:3" | "landscape" => {
            if is_gpt_image {
                "1536x1024"
            } else {
                "1792x1024"
            }
        }
        "9:16" | "3:4" | "portrait" => {
            if is_gpt_image {
                "1024x1536"
            } else {
                "1024x1792"
            }
        }
        _ => "1024x1024",
    }
}

fn detect_image_extension(bytes: &[u8], hint_mime: Option<&str>) -> &'static str {
    if bytes.len() >= 8 && bytes[0..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        "png"
    } else if bytes.len() >= 3 && bytes[0..3] == [0xFF, 0xD8, 0xFF] {
        "jpg"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "webp"
    } else if let Some(m) = hint_mime {
        if m.contains("jpeg") || m.contains("jpg") {
            "jpg"
        } else if m.contains("webp") {
            "webp"
        } else {
            "png"
        }
    } else {
        "png"
    }
}

/// Calls an OpenAI-compatible `/images/generations` endpoint (used by OpenAI Direct & TokenMurah).
pub async fn call_openai_compatible_image_api(
    client: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    model: &str,
    prompt: &str,
    aspect_ratio: Option<&str>,
) -> Result<ImageEndpointResult, String> {
    let endpoint = format!("{}/images/generations", base_url.trim_end_matches('/'));
    let size = openai_size_for_aspect(aspect_ratio, model);
    let is_gpt_image = model.to_lowercase().contains("gpt-image");

    let mut body = json!({
        "model": model,
        "prompt": prompt,
        "n": 1,
        "size": size,
    });
    if !is_gpt_image {
        body["response_format"] = json!("b64_json");
    }

    let resp = client
        .post(&endpoint)
        .bearer_auth(api_key)
        .timeout(Duration::from_secs(90))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Image API connection failed: {e}"))?;

    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| format!("Failed reading image API response: {e}"))?;

    if !status.is_success() {
        let detail = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
            .unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
        return Err(format!(
            "Image generation error ({}): {}",
            status.as_u16(),
            detail
        ));
    }

    let parsed: Value = serde_json::from_str(&text)
        .map_err(|_| "Invalid JSON returned by image generation endpoint.".to_string())?;
    let first = parsed
        .get("data")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .ok_or_else(|| "Image generation endpoint returned no image data.".to_string())?;

    let revised_prompt = first
        .get("revised_prompt")
        .and_then(Value::as_str)
        .map(str::to_string);

    if let Some(b64) = first.get("b64_json").and_then(Value::as_str) {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .map_err(|e| format!("Invalid base64 image returned by provider: {e}"))?;
        let ext = detect_image_extension(&bytes, None).to_string();
        return Ok(ImageEndpointResult {
            bytes,
            extension: ext,
            revised_prompt,
        });
    }

    if let Some(url) = first.get("url").and_then(Value::as_str) {
        if !url.starts_with("https://") && !url.starts_with("http://127.0.0.1") {
            return Err("Provider returned an unsafe image URL.".to_string());
        }
        let img_resp = client
            .get(url)
            .timeout(Duration::from_secs(45))
            .send()
            .await
            .map_err(|e| format!("Failed downloading generated image: {e}"))?;
        if !img_resp.status().is_success() {
            return Err(format!(
                "Failed downloading generated image (HTTP {}).",
                img_resp.status().as_u16()
            ));
        }
        let bytes = img_resp
            .bytes()
            .await
            .map_err(|e| format!("Failed reading generated image bytes: {e}"))?
            .to_vec();
        let ext = detect_image_extension(&bytes, None).to_string();
        return Ok(ImageEndpointResult {
            bytes,
            extension: ext,
            revised_prompt,
        });
    }

    Err("Provider response contained neither b64_json nor url.".to_string())
}

/// Calls Google Gemini native image generation (`generateContent` with IMAGE modality)
/// or Imagen (`predict`) endpoint.
pub async fn call_gemini_image_api(
    client: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    model: &str,
    prompt: &str,
    aspect_ratio: Option<&str>,
) -> Result<ImageEndpointResult, String> {
    let clean_model = model.trim().strip_prefix("models/").unwrap_or(model.trim());

    if clean_model.to_lowercase().contains("imagen") {
        let endpoint = format!(
            "{}/models/{}:predict",
            base_url.trim_end_matches('/'),
            clean_model
        );
        let ar = match aspect_ratio.unwrap_or("1:1").trim() {
            "16:9" | "9:16" | "4:3" | "3:4" | "1:1" => aspect_ratio.unwrap_or("1:1"),
            _ => "1:1",
        };
        let payload = json!({
            "instances": [{ "prompt": prompt }],
            "parameters": {
                "sampleCount": 1,
                "aspectRatio": ar,
            }
        });
        let resp = client
            .post(&endpoint)
            .header("x-goog-api-key", api_key)
            .timeout(Duration::from_secs(90))
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("Gemini Imagen connection failed: {e}"))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| format!("Failed reading Gemini Imagen response: {e}"))?;
        if !status.is_success() {
            let detail = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
                .unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
            return Err(format!(
                "Gemini Imagen error ({}): {}",
                status.as_u16(),
                detail
            ));
        }

        let parsed: Value = serde_json::from_str(&text)
            .map_err(|_| "Invalid JSON from Gemini Imagen endpoint.".to_string())?;
        let pred = parsed
            .get("predictions")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .ok_or_else(|| "Gemini Imagen returned no predictions.".to_string())?;
        let b64 = pred
            .get("bytesBase64Encoded")
            .and_then(Value::as_str)
            .ok_or_else(|| "Gemini Imagen prediction missing bytesBase64Encoded.".to_string())?;
        let mime_hint = pred.get("mimeType").and_then(Value::as_str);
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .map_err(|e| format!("Invalid Imagen base64 payload: {e}"))?;
        let ext = detect_image_extension(&bytes, mime_hint).to_string();
        return Ok(ImageEndpointResult {
            bytes,
            extension: ext,
            revised_prompt: None,
        });
    }

    // Gemini native multimodal image generation (`generateContent` with responseModalities: ["TEXT", "IMAGE"])
    let endpoint = format!(
        "{}/models/{}:generateContent",
        base_url.trim_end_matches('/'),
        clean_model
    );
    let payload = json!({
        "contents": [{
            "role": "user",
            "parts": [{ "text": prompt }]
        }],
        "generationConfig": {
            "responseModalities": ["TEXT", "IMAGE"]
        }
    });

    let resp = client
        .post(&endpoint)
        .header("x-goog-api-key", api_key)
        .timeout(Duration::from_secs(90))
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("Gemini image generation connection failed: {e}"))?;
    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| format!("Failed reading Gemini image response: {e}"))?;

    if !status.is_success() {
        let detail = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
            .unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
        return Err(format!(
            "Gemini image generation error ({}): {}",
            status.as_u16(),
            detail
        ));
    }

    let parsed: Value = serde_json::from_str(&text)
        .map_err(|_| "Invalid JSON from Gemini image generation endpoint.".to_string())?;
    let parts = parsed
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
        .ok_or_else(|| "Gemini returned no content parts for image generation.".to_string())?;

    for part in parts {
        let inline = part.get("inlineData").or_else(|| part.get("inline_data"));
        if let Some(data_obj) = inline {
            if let Some(b64) = data_obj.get("data").and_then(Value::as_str) {
                let mime_hint = data_obj
                    .get("mimeType")
                    .or_else(|| data_obj.get("mime_type"))
                    .and_then(Value::as_str);
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(b64.trim())
                    .map_err(|e| format!("Invalid Gemini base64 image data: {e}"))?;
                let ext = detect_image_extension(&bytes, mime_hint).to_string();
                return Ok(ImageEndpointResult {
                    bytes,
                    extension: ext,
                    revised_prompt: None,
                });
            }
        }
    }

    Err("Gemini response did not include generated image data.".to_string())
}

/// High-level AI Image Generation pipeline:
/// 1. Resolves active configured provider variants with image generation capability
/// 2. Calls the provider's real image generation API (trying fallback variants on failure)
/// 3. Validates returned image signature & stores it in `<app_data_dir>/files/generated/`
/// 4. Records `files`, `file_generation_jobs`, and `file_conversation_links` in SQLite
pub async fn generate_and_store_image(
    db: &Database,
    app_data_dir: &Path,
    http_client: &reqwest::Client,
    credentials: &dyn CredentialStore,
    spec: &ImageGenerationSpec,
    conversation_id: Option<&str>,
    message_id: Option<&str>,
) -> Result<ImageGenerationOutcome, String> {
    let trimmed_prompt = spec.prompt.trim();
    if trimmed_prompt.is_empty() {
        return Err("Image prompt cannot be empty.".to_string());
    }

    let full_prompt = match spec
        .style
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(style) => format!("{trimmed_prompt}. Visual style: {style}"),
        None => trimmed_prompt.to_string(),
    };

    let saved_cfg = load_image_gen_settings(db);
    let is_custom_cfg = saved_cfg.mode.eq_ignore_ascii_case("custom");

    let cfg_provider = if is_custom_cfg && !saved_cfg.provider.trim().is_empty() {
        Some(saved_cfg.provider.trim().to_string())
    } else {
        None
    };
    let cfg_variant_id = if is_custom_cfg {
        saved_cfg
            .variant_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    } else {
        None
    };
    let cfg_model = if is_custom_cfg {
        let custom = saved_cfg.custom_model.trim();
        let selected = saved_cfg.model.trim();
        if !custom.is_empty() {
            Some(custom.to_string())
        } else if !selected.is_empty() {
            Some(selected.to_string())
        } else {
            None
        }
    } else {
        None
    };

    let effective_provider = spec
        .provider
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or(cfg_provider);
    let effective_model = spec
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or(cfg_model);
    let effective_aspect_ratio = spec
        .aspect_ratio
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            let def = saved_cfg.default_aspect_ratio.trim();
            if matches!(def, "1:1" | "16:9" | "9:16" | "4:3" | "3:4") {
                Some(def.to_string())
            } else {
                None
            }
        });

    let targets = resolve_image_targets(
        db,
        credentials,
        effective_provider.as_deref(),
        cfg_variant_id.as_deref(),
        effective_model.as_deref(),
        saved_cfg.auto_fallback,
    )?;

    let short_title: String = trimmed_prompt.chars().take(60).collect();
    let spec_json = serde_json::to_string(spec).ok();
    let job = file_repo::create_generation_job(
        db,
        conversation_id,
        message_id,
        "png",
        &short_title,
        Some(&targets[0].model_id),
        Some(&targets[0].provider_id),
        spec_json.as_deref(),
    )?;

    let mut attempt_errors: Vec<String> = Vec::new();
    let mut chosen_result: Option<(ResolvedImageTarget, ImageEndpointResult)> = None;

    for target in targets {
        let attempt = match target.provider_id.as_str() {
            PROVIDER_GEMINI => {
                call_gemini_image_api(
                    http_client,
                    &target.base_url,
                    &target.api_key,
                    &target.model_id,
                    &full_prompt,
                    effective_aspect_ratio.as_deref(),
                )
                .await
            }
            PROVIDER_OPENAI | PROVIDER_TOKENMURAH => {
                call_openai_compatible_image_api(
                    http_client,
                    &target.base_url,
                    &target.api_key,
                    &target.model_id,
                    &full_prompt,
                    effective_aspect_ratio.as_deref(),
                )
                .await
            }
            _ => continue,
        };

        match attempt {
            Ok(img) => {
                let _ = &target.variant_id;
                chosen_result = Some((target, img));
                break;
            }
            Err(err) => {
                attempt_errors.push(format!("{} ({}): {}", target.provider_id, target.model_id, err));
            }
        }
    }

    let Some((target, img)) = chosen_result else {
        let combined_error = if attempt_errors.is_empty() {
            "Image generation failed across all configured providers.".to_string()
        } else {
            attempt_errors.join(" | ")
        };
        let _ = file_repo::finish_generation_job(
            db,
            &job.id,
            "failed",
            None,
            None,
            Some(&combined_error),
        );
        return Err(combined_error);
    };

    let desired_name = spec
        .filename
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            let slug: String = trimmed_prompt
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == ' ' || *c == '-')
                .take(40)
                .collect::<String>()
                .trim()
                .replace(' ', "-")
                .to_lowercase();
            let base = if slug.is_empty() {
                "aera-image".to_string()
            } else {
                slug
            };
            format!("{base}.{}", img.extension)
        });

    let summary = format!("Generated via {} ({})", target.provider_id, target.model_id);

    match storage::store_generated_file(
        db,
        app_data_dir,
        &desired_name,
        &img.extension,
        &img.bytes,
        conversation_id,
        message_id,
        Some(summary.clone()),
    ) {
        Ok(file) => {
            let _ = file_repo::finish_generation_job(
                db,
                &job.id,
                "completed",
                Some(&file.id),
                Some(&summary),
                None,
            );
            Ok(ImageGenerationOutcome {
                file,
                job_id: job.id,
                provider_used: target.provider_id,
                model_used: target.model_id,
                revised_prompt: img.revised_prompt,
            })
        }
        Err(err) => {
            let _ = file_repo::finish_generation_job(db, &job.id, "failed", None, None, Some(&err));
            Err(err)
        }
    }
}
