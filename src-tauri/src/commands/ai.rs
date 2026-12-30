use crate::ai::providers::mock::MockProvider;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use tauri::State;
use tauri::ipc::Channel;

use crate::ai::{
    adaptive_router::{self, AdaptiveRoutingInput, AttachmentRoutingContext},
    catalog::{self, ModelCatalogEntry},
    context_mentions::{self, ContextMentionSuggestion, ContextRef},
    error::AIError,
    gateway::{self, AIGateway},
    identity, memory as ai_memory, preferences,
    providers::{
        AIFileAttachment, AIMessage, AIRequest, AIResponse, AIResponseMode, PROVIDER_CUSTOM,
        PROVIDER_GEMINI, PROVIDER_OPENAI, PROVIDER_TOKENMURAH, ProviderCapabilities,
        ProviderCapability, ProviderMetadata, ProviderRegistry, SUPPORTED_PROVIDERS,
        StreamCancelToken, StreamProvider, VariantBoundProvider, is_supported_provider,
        provider_display_name,
    },
    routing::RoutingConfig,
    title as ai_title, web_tools,
};

use crate::database::{
    Database,
    repositories::{
        conversation as conversation_repo,
        files::{self as file_repo, ConversationFileEntry, FileRecord},
        message,
        provider_variant::{self, ProviderVariantRecord},
        settings,
    },
};
use crate::files::{
    adapters as file_adapters, image_gen as file_image_gen, security::wrap_untrusted_file_content,
    storage as file_storage, tools as file_tools,
};
use crate::security::{CredentialStore, EncryptedVaultStore};
use crate::state::AppState;
use std::path::Path;

const ROUTING_SETTING_KEY: &str = "ai.routing";

fn models_cache_setting_key(provider: &str) -> String {
    format!("ai.models_cache.{provider}")
}

fn variant_models_cache_setting_key(variant_id: &str) -> String {
    format!("ai.models_cache.variant.{variant_id}")
}

fn record_provider_verification(database: &Database, provider_id: &str, verified: bool) {
    if is_supported_provider(provider_id) {
        let key = format!("security.verified.{provider_id}");
        let _ = settings::set(database, &key, if verified { "true" } else { "false" });
    }
}

fn record_variant_verification(database: &Database, variant_id: &str, verified: bool) {
    let key = format!("security.verified.variant.{}", variant_id.trim());
    let _ = settings::set(database, &key, if verified { "true" } else { "false" });
}

fn format_ai_error(provider_id: &str, error: &AIError) -> String {
    let label = provider_display_name(provider_id);
    match error {
        AIError::Authentication => {
            format!("Authentication failed for {label}. Please verify your API key in Settings.")
        }
        AIError::InvalidRequest { status } => format!(
            "{label} rejected the request or model identifier (HTTP {status}). Check the selected model in Settings."
        ),
        AIError::RateLimited => format!(
            "{label} rate limit reached (HTTP 429). Wait a moment or configure a fallback provider."
        ),
        AIError::Timeout => format!("Request to {label} timed out."),
        AIError::Network => format!("Network connection to {label} failed."),
        AIError::Server { status } => format!("{label} returned a server error (HTTP {status})."),
        AIError::Cancelled => "AI stream cancelled by user.".to_string(),
        AIError::Unknown(msg) => format!("{label} error: {msg}"),
    }
}

// Memuat RoutingConfig aktif dari SQLite; bila belum pernah disimpan atau masih template kosong,
// gunakan preset multi-provider terverifikasi. Jika JSON rusak atau tidak valid, kembalikan error eksplisit.
pub(crate) fn load_effective_routing_config(database: &Database) -> Result<RoutingConfig, String> {
    let Some(saved_config) = settings::get(database, ROUTING_SETTING_KEY)? else {
        return Ok(RoutingConfig::recommended_defaults());
    };

    let config: RoutingConfig = serde_json::from_str(&saved_config)
        .map_err(|error| format!("Invalid routing configuration: {error}"))?;

    let all_empty = config.quick.model.trim().is_empty()
        && config.conversation.model.trim().is_empty()
        && config.deep.model.trim().is_empty();
    if all_empty {
        return Ok(RoutingConfig::recommended_defaults());
    }

    config.normalized()
}

fn has_saved_routing_config(database: &Database) -> bool {
    let Ok(Some(saved_config)) = settings::get(database, ROUTING_SETTING_KEY) else {
        return false;
    };
    let Ok(config) = serde_json::from_str::<RoutingConfig>(&saved_config) else {
        return true;
    };
    !(config.quick.model.trim().is_empty()
        && config.conversation.model.trim().is_empty()
        && config.deep.model.trim().is_empty())
}

fn is_non_chat_model_id(model_id: &str) -> bool {
    let lower = model_id.to_lowercase();
    [
        "embedding",
        "embed-",
        "whisper",
        "tts-",
        "dall-e",
        "imagen",
        "moderation",
        "rerank",
        "transcribe",
        "realtime",
        "sora",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

fn pick_best_default_chat_model(models: &[String], mode: AIResponseMode) -> String {
    let chat_models: Vec<&String> = models
        .iter()
        .filter(|m| !m.trim().is_empty() && !is_non_chat_model_id(m))
        .collect();

    if chat_models.is_empty() {
        return match mode {
            AIResponseMode::Quick | AIResponseMode::Conversation => "gpt-4o-mini".to_string(),
            AIResponseMode::Deep => "gpt-4o".to_string(),
        };
    }

    let keywords: &[&str] = match mode {
        AIResponseMode::Quick => &["flash-lite", "mini", "haiku", "nano", "flash", "luna"],
        AIResponseMode::Conversation => &["3.8-flash", "flash", "gpt-4o", "sonnet", "luna", "chat"],
        AIResponseMode::Deep => &["sol", "pro", "opus", "gpt-6", "gpt-4.1", "o3", "o1", "reason"],
    };

    for kw in keywords {
        if let Some(found) = chat_models
            .iter()
            .find(|m| m.to_lowercase().contains(kw))
        {
            return (*found).clone();
        }
    }

    chat_models[0].clone()
}

fn default_model_for_provider_and_variant(
    database: &Database,
    variant: &ProviderVariantRecord,
    mode: AIResponseMode,
) -> String {
    match variant.provider_id.as_str() {
        PROVIDER_OPENAI => match mode {
            AIResponseMode::Quick | AIResponseMode::Conversation => "gpt-6-luna".to_string(),
            AIResponseMode::Deep => "gpt-6.1-sol".to_string(),
        },
        PROVIDER_GEMINI => match mode {
            AIResponseMode::Quick => "gemini-3.5-flash-lite".to_string(),
            AIResponseMode::Conversation | AIResponseMode::Deep => "gemini-3.8-flash".to_string(),
        },
        PROVIDER_TOKENMURAH | PROVIDER_CUSTOM => {
            let cached = load_cached_variant_models(database, &variant.id).unwrap_or_default();
            pick_best_default_chat_model(&cached, mode)
        }
        _ => "gpt-4o-mini".to_string(),
    }
}

/// Memuat `RoutingConfig` efektif dengan resolusi otomatis ke varian aktif yang memiliki API key
/// apabila pengguna belum pernah menyimpan konfigurasi Model Routing secara eksplisit.
pub(crate) fn resolve_effective_routing_config(
    database: &Database,
    credentials: &dyn CredentialStore,
) -> Result<RoutingConfig, String> {
    if has_saved_routing_config(database) {
        return load_effective_routing_config(database);
    }

    let mut defaults = RoutingConfig::recommended_defaults();
    let variants = provider_variant::list(database).unwrap_or_default();
    let active_variants: Vec<&ProviderVariantRecord> = variants
        .iter()
        .filter(|v| v.enabled && credentials.has_variant(&v.id).unwrap_or(false))
        .collect();

    if active_variants.is_empty() {
        return Ok(defaults);
    }

    let pick_active = |provider_id: &str| -> Option<&ProviderVariantRecord> {
        active_variants
            .iter()
            .copied()
            .find(|v| v.provider_id == provider_id)
    };

    for mode in [
        AIResponseMode::Quick,
        AIResponseMode::Conversation,
        AIResponseMode::Deep,
    ] {
        let route = defaults.get_route_mut(mode);
        if let Some(primary_v) = pick_active(&route.provider) {
            route.variant_id = Some(primary_v.id.clone());
            if let Some(fb_p) = route.fallback_provider.clone() {
                if let Some(fb_v) = pick_active(&fb_p).filter(|v| v.id != primary_v.id) {
                    route.fallback_variant_id = Some(fb_v.id.clone());
                } else {
                    route.fallback_provider = None;
                    route.fallback_variant_id = None;
                    route.fallback_model = None;
                }
            }
        } else if let Some(fb_v) = route
            .fallback_provider
            .as_deref()
            .and_then(|fb_p| pick_active(fb_p))
        {
            route.provider = fb_v.provider_id.clone();
            route.variant_id = Some(fb_v.id.clone());
            route.model = route
                .fallback_model
                .clone()
                .unwrap_or_else(|| default_model_for_provider_and_variant(database, fb_v, mode));
            route.fallback_provider = None;
            route.fallback_variant_id = None;
            route.fallback_model = None;
        } else {
            let primary_v = active_variants[0];
            route.provider = primary_v.provider_id.clone();
            route.variant_id = Some(primary_v.id.clone());
            route.model = default_model_for_provider_and_variant(database, primary_v, mode);

            if let Some(fb_v) = active_variants.iter().copied().find(|v| v.id != primary_v.id) {
                route.fallback_provider = Some(fb_v.provider_id.clone());
                route.fallback_variant_id = Some(fb_v.id.clone());
                route.fallback_model =
                    Some(default_model_for_provider_and_variant(database, fb_v, mode));
            } else {
                route.fallback_provider = None;
                route.fallback_variant_id = None;
                route.fallback_model = None;
            }
        }
    }

    Ok(defaults)
}

async fn ensure_auto_routing_models_cached(
    database: &Database,
    gateway: &AIGateway,
    credentials: &dyn CredentialStore,
    variants: &[ProviderVariantRecord],
) {
    if has_saved_routing_config(database) {
        return;
    }
    for v in variants {
        if v.enabled
            && (v.provider_id == PROVIDER_TOKENMURAH || v.provider_id == PROVIDER_CUSTOM)
            && credentials.has_variant(&v.id).unwrap_or(false)
            && load_cached_variant_models(database, &v.id).is_none()
        {
            let _ = list_models_for_variant_with_store(
                database,
                gateway,
                credentials,
                &v.provider_id,
                v,
                true,
            )
            .await;
        }
    }
}

/// Transkripsi audio WAV (base64) untuk Voice Mode fallback saat berjalan di binary `tauri dev`
/// (ketika Apple SFSpeechRecognizer TCC tidak tersedia pada parent Terminal/IDE).
/// Mendukung pilihan custom provider/variant/model dari Settings, atau Smart Fallback otomatis.
#[tauri::command]
pub async fn voice_transcribe_audio(
    audio_wav_base64: String,
    locale: Option<String>,
    provider: Option<String>,
    variant_id: Option<String>,
    model: Option<String>,
    state: State<'_, AppState>,
    ai_gateway: State<'_, Arc<AIGateway>>,
) -> Result<String, String> {
    let trimmed = audio_wav_base64.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }

    let store = EncryptedVaultStore::new(&state.app_data_dir);
    let client = ai_gateway.http_client();
    let lang_hint = locale.unwrap_or_else(|| "id-ID".to_string());
    let prompt = format!(
        "You are a strict speech-to-text transcriber (language hint: {lang_hint}). Listen ONLY to the attached audio file and transcribe the exact spoken words without quotes or commentary. CRITICAL: If NO audio file is attached, or you cannot access/hear the audio, you MUST reply with exactly: [NO_AUDIO]. If the audio is pure silence or background noise with no speech, reply with exactly: [SILENCE]. Never invent, guess, or hallucinate a sentence."
    );

    let parse_transcript_or_reject = |raw: &str| -> Result<String, &'static str> {
        let cleaned = raw.trim();
        let lower = cleaned.to_lowercase();
        if lower.contains("[no_audio]")
            || lower.contains("no audio")
            || lower.contains("cannot hear")
            || lower.contains("tidak ada audio")
            || lower.contains("tidak menerima audio")
        {
            return Err("model_ignored_audio");
        }
        if lower == "[silence]" || lower.contains("[silence]") {
            return Ok(String::new());
        }
        Ok(cleaned.to_string())
    };

    let load_keys = |provider_id: &str| -> Vec<String> {
        let mut keys = Vec::new();
        if let Ok(variants) = provider_variant::list_by_provider(&state.database, provider_id) {
            for v in variants.into_iter().filter(|v| v.enabled) {
                if let Ok(Some(k)) = store.get_variant(&v.id) {
                    let k = k.trim().to_string();
                    if !k.is_empty() && !keys.contains(&k) {
                        keys.push(k);
                    }
                }
            }
        }
        if let Ok(Some(k)) = store.get(provider_id) {
            let k = k.trim().to_string();
            if !k.is_empty() && !keys.contains(&k) {
                keys.push(k);
            }
        }
        keys
    };

    let mut errors: Vec<String> = Vec::new();
    let req_timeout = std::time::Duration::from_secs(12);

    // 0. If user explicitly selected a custom transcription provider/variant/model in Settings, try it FIRST!
    if let (Some(custom_provider), Some(raw_custom_model)) = (
        provider.as_deref().map(str::trim).filter(|s| !s.is_empty()),
        model.as_deref().map(str::trim).filter(|s| !s.is_empty()),
    ) {
        // Strip legacy composite catalog IDs (`provider:variant_id:api_model_id` -> `api_model_id`)
        let custom_model_owned = if raw_custom_model.matches(':').count() >= 2 {
            raw_custom_model
                .splitn(3, ':')
                .nth(2)
                .unwrap_or(raw_custom_model)
                .to_string()
        } else {
            raw_custom_model.to_string()
        };
        let custom_model = custom_model_owned.as_str();
        let mut custom_key: Option<String> = None;
        if let Some(vid) = variant_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if let Ok(Some(k)) = store.get_variant(vid) {
                if !k.trim().is_empty() {
                    custom_key = Some(k.trim().to_string());
                }
            }
        }
        if custom_key.is_none() {
            custom_key = load_keys(custom_provider).into_iter().next();
        }
        if let Some(api_key) = custom_key {
            if custom_provider == "gemini" {
                let url = format!(
                    "https://generativelanguage.googleapis.com/v1beta/models/{custom_model}:generateContent"
                );
                let payload = serde_json::json!({
                    "contents": [{
                        "role": "user",
                        "parts": [
                            { "text": prompt },
                            { "inlineData": { "mimeType": "audio/wav", "data": trimmed } }
                        ]
                    }],
                    "generationConfig": { "temperature": 0.0, "maxOutputTokens": 512 }
                });
                match client
                    .post(&url)
                    .timeout(req_timeout)
                    .header("x-goog-api-key", &api_key)
                    .json(&payload)
                    .send()
                    .await
                {
                    Ok(resp) if resp.status().is_success() => {
                        if let Ok(body) = resp.json::<serde_json::Value>().await {
                            let text = body
                                .get("candidates")
                                .and_then(|c| c.get(0))
                                .and_then(|c| c.get("content"))
                                .and_then(|c| c.get("parts"))
                                .and_then(|p| p.as_array())
                                .map(|parts| {
                                    parts
                                        .iter()
                                        .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
                                        .collect::<Vec<_>>()
                                        .join(" ")
                                })
                                .unwrap_or_default()
                                .trim()
                                .to_string();
                            match parse_transcript_or_reject(&text) {
                                Ok(valid) => return Ok(valid),
                                Err(_) => errors.push(format!(
                                    "Custom Gemini {custom_model}: model did not receive audio"
                                )),
                            }
                        }
                    }
                    Ok(resp) => {
                        errors.push(format!("Custom Gemini {custom_model}: HTTP {}", resp.status().as_u16()));
                    }
                    Err(e) => {
                        errors.push(format!("Custom Gemini {custom_model}: {e}"));
                    }
                }
            } else {
                let base_url = if custom_provider == "tokenmurah" {
                    gateway::TOKENMURAH_DEFAULT_BASE_URL
                } else {
                    "https://api.openai.com/v1"
                };
                let endpoint = format!("{}/chat/completions", base_url.trim_end_matches('/'));
                let payload = serde_json::json!({
                    "model": custom_model,
                    "temperature": 0.0,
                    "max_tokens": 512,
                    "messages": [{
                        "role": "user",
                        "content": [
                            { "type": "text", "text": prompt },
                            {
                                "type": "input_audio",
                                "input_audio": { "data": trimmed, "format": "wav" }
                            }
                        ]
                    }]
                });
                match client
                    .post(&endpoint)
                    .timeout(req_timeout)
                    .bearer_auth(&api_key)
                    .json(&payload)
                    .send()
                    .await
                {
                    Ok(resp) if resp.status().is_success() => {
                        if let Ok(body) = resp.json::<serde_json::Value>().await {
                            let text = body
                                .get("choices")
                                .and_then(|c| c.get(0))
                                .and_then(|c| c.get("message"))
                                .and_then(|m| m.get("content"))
                                .and_then(|c| c.as_str())
                                .unwrap_or("")
                                .trim()
                                .to_string();
                            match parse_transcript_or_reject(&text) {
                                Ok(valid) => return Ok(valid),
                                Err(_) => errors.push(format!(
                                    "Custom {custom_provider} {custom_model}: model does not support audio input"
                                )),
                            }
                        }
                    }
                    Ok(resp) => {
                        errors.push(format!(
                            "Custom {custom_provider} {custom_model}: HTTP {}",
                            resp.status().as_u16()
                        ));
                    }
                    Err(e) => {
                        errors.push(format!("Custom {custom_provider} {custom_model}: {e}"));
                    }
                }
            }
        }
    }

    // 1. Try Google Gemini Direct (native inlineData audio/wav — fastest audio-native path)
    let gemini_keys = load_keys("gemini");
    if !gemini_keys.is_empty() {
        let payload = serde_json::json!({
            "contents": [{
                "role": "user",
                "parts": [
                    { "text": prompt },
                    {
                        "inlineData": {
                            "mimeType": "audio/wav",
                            "data": trimmed
                        }
                    }
                ]
            }],
            "generationConfig": {
                "temperature": 0.0,
                "maxOutputTokens": 512
            }
        });

        for api_key in &gemini_keys {
            for model in ["gemini-2.5-flash-lite", "gemini-2.5-flash", "gemini-2.0-flash"] {
                let url = format!(
                    "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
                );
                match client
                    .post(&url)
                    .timeout(req_timeout)
                    .header("x-goog-api-key", api_key)
                    .json(&payload)
                    .send()
                    .await
                {
                    Ok(resp) if resp.status().is_success() => {
                        if let Ok(body) = resp.json::<serde_json::Value>().await {
                            let text = body
                                .get("candidates")
                                .and_then(|c| c.get(0))
                                .and_then(|c| c.get("content"))
                                .and_then(|c| c.get("parts"))
                                .and_then(|p| p.as_array())
                                .map(|parts| {
                                    parts
                                        .iter()
                                        .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
                                        .collect::<Vec<_>>()
                                        .join(" ")
                                })
                                .unwrap_or_default()
                                .trim()
                                .to_string();
                            if let Ok(valid) = parse_transcript_or_reject(&text) {
                                return Ok(valid);
                            }
                        }
                    }
                    Ok(resp) => {
                        let code = resp.status().as_u16();
                        errors.push(format!("Gemini {model}: HTTP {code}"));
                        // Fail fast on auth errors so we don't waste time retrying 3 models with an invalid key
                        if code == 401 || code == 403 {
                            break;
                        }
                    }
                    Err(e) => {
                        errors.push(format!("Gemini {model}: {e}"));
                        break;
                    }
                }
            }
        }
    }

    // Helper for OpenAI-compatible input_audio transcription (TokenMurah & OpenAI Direct)
    let try_openai_compatible_audio = |base_url: String,
                                       api_key: String,
                                       models: Vec<String>,
                                       label: &'static str| {
        let client = client.clone();
        let prompt = prompt.clone();
        let audio_b64 = trimmed.to_string();
        async move {
            let endpoint = format!("{}/chat/completions", base_url.trim_end_matches('/'));
            let mut local_errs = Vec::new();
            for model in models {
                let payload = serde_json::json!({
                    "model": model,
                    "temperature": 0.0,
                    "max_tokens": 512,
                    "messages": [{
                        "role": "user",
                        "content": [
                            { "type": "text", "text": prompt },
                            {
                                "type": "input_audio",
                                "input_audio": {
                                    "data": audio_b64,
                                    "format": "wav"
                                }
                            }
                        ]
                    }]
                });

                match client
                    .post(&endpoint)
                    .timeout(req_timeout)
                    .bearer_auth(&api_key)
                    .json(&payload)
                    .send()
                    .await
                {
                    Ok(resp) if resp.status().is_success() => {
                        if let Ok(body) = resp.json::<serde_json::Value>().await {
                            let text = body
                                .get("choices")
                                .and_then(|c| c.get(0))
                                .and_then(|c| c.get("message"))
                                .and_then(|m| m.get("content"))
                                .and_then(|c| c.as_str())
                                .unwrap_or("")
                                .trim()
                                .to_string();
                            let lower = text.to_lowercase();
                            if lower.contains("[no_audio]")
                                || lower.contains("no audio")
                                || lower.contains("cannot hear")
                                || lower.contains("tidak ada audio")
                            {
                                local_errs.push(format!("{label} {model}: ignored audio input"));
                                continue;
                            }
                            if lower.contains("[silence]") {
                                return Ok(String::new());
                            }
                            return Ok(text);
                        }
                    }
                    Ok(resp) => {
                        let code = resp.status().as_u16();
                        local_errs.push(format!("{label} {model}: HTTP {code}"));
                        if code == 401 || code == 403 {
                            break;
                        }
                    }
                    Err(e) => {
                        local_errs.push(format!("{label} {model}: {e}"));
                        break;
                    }
                }
            }
            Err(local_errs)
        }
    };

    // 2. Try TokenMurah (prioritize fastest audio-capable Gemini flash models, cap to 3 attempts)
    let tm_keys = load_keys("tokenmurah");
    if !tm_keys.is_empty() {
        let mut tm_models: Vec<String> = vec![
            "c/gemini-3.5-flash-lite".to_string(),
            "gemini-2.5-flash".to_string(),
            "gpt-4o-audio-preview".to_string(),
        ];
        if let Ok(routing) = resolve_effective_routing_config(&state.database, &store) {
            for candidate in [
                routing.quick.fallback_model.as_deref(),
                Some(routing.conversation.model.as_str()),
            ]
            .into_iter()
            .flatten()
            {
                let m = candidate.trim();
                let lower = m.to_lowercase();
                if !m.is_empty()
                    && (lower.contains("gemini") || lower.contains("audio"))
                    && !tm_models.iter().any(|x| x == m)
                {
                    tm_models.insert(0, m.to_string());
                }
            }
        }
        tm_models.truncate(3);

        // Try the first configured TokenMurah key first to avoid duplicate latency across identical proxy keys
        if let Some(api_key) = tm_keys.into_iter().next() {
            match try_openai_compatible_audio(
                gateway::TOKENMURAH_DEFAULT_BASE_URL.to_string(),
                api_key,
                tm_models,
                "TokenMurah",
            )
            .await
            {
                Ok(text) => return Ok(text),
                Err(mut errs) => errors.append(&mut errs),
            }
        }
    }

    // 3. Try OpenAI Direct (gpt-4o-mini-audio-preview)
    let openai_keys = load_keys("openai");
    if let Some(api_key) = openai_keys.into_iter().next() {
        match try_openai_compatible_audio(
            "https://api.openai.com/v1".to_string(),
            api_key,
            vec!["gpt-4o-mini-audio-preview".to_string()],
            "OpenAI",
        )
        .await
        {
            Ok(text) => return Ok(text),
            Err(mut errs) => errors.append(&mut errs),
        }
    }

    if errors.is_empty() {
        Err(
            "Voice transcription in dev mode requires a configured Gemini, TokenMurah, or OpenAI API key (or run the bundled Aera.app for native Apple Speech)."
                .to_string(),
        )
    } else {
        let summary = errors.into_iter().take(3).collect::<Vec<_>>().join(" · ");
        Err(format!("Transkripsi audio gagal ({summary})."))
    }
}

// --- ElevenLabs TTS Integration (Free & Paid Tier + Vault API Key + Auto-Fallback to macOS Built-in) ---

const ELEVENLABS_SECRET_KEY: &str = "tts.elevenlabs.api_key";

#[derive(Debug, Clone, Serialize)]
pub struct ElevenLabsVoiceItem {
    pub voice_id: String,
    pub name: String,
    pub category: String,
    pub accent: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ElevenLabsSubscriptionInfo {
    pub configured: bool,
    pub tier: String,
    pub character_count: u64,
    pub character_limit: u64,
    pub remaining_characters: u64,
    pub next_reset_unix: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ElevenLabsSpeakOutcome {
    pub engine_used: String, // "elevenlabs" | "macos_fallback"
    pub fallback_reason: Option<String>,
}

fn sanitize_text_for_tts(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_fence = false;
    for line in raw.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if !in_fence {
            out.push_str(line);
            out.push(' ');
        }
    }
    for token in ["**", "__", "##", "#", "`", "*", "> "] {
        out = out.replace(token, "");
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[tauri::command]
pub fn save_elevenlabs_api_key(
    api_key: String,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let trimmed = api_key.trim();
    if trimmed.is_empty() {
        return Err("ElevenLabs API key cannot be empty.".to_string());
    }
    let store = EncryptedVaultStore::new(&state.app_data_dir);
    store.save_secret(ELEVENLABS_SECRET_KEY, trimmed)?;
    Ok(true)
}

#[tauri::command]
pub fn delete_elevenlabs_api_key(state: State<'_, AppState>) -> Result<bool, String> {
    let store = EncryptedVaultStore::new(&state.app_data_dir);
    store.delete_secret(ELEVENLABS_SECRET_KEY)?;
    Ok(true)
}

#[tauri::command]
pub fn has_elevenlabs_api_key(state: State<'_, AppState>) -> Result<bool, String> {
    let store = EncryptedVaultStore::new(&state.app_data_dir);
    Ok(store
        .get_secret(ELEVENLABS_SECRET_KEY)?
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false))
}

#[tauri::command]
pub async fn elevenlabs_list_voices(
    state: State<'_, AppState>,
    ai_gateway: State<'_, Arc<AIGateway>>,
) -> Result<Vec<ElevenLabsVoiceItem>, String> {
    let store = EncryptedVaultStore::new(&state.app_data_dir);
    let api_key = store
        .get_secret(ELEVENLABS_SECRET_KEY)?
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "ElevenLabs API key belum disimpan di Settings.".to_string())?;

    let resp = ai_gateway
        .http_client()
        .get("https://api.elevenlabs.io/v1/voices")
        .timeout(std::time::Duration::from_secs(12))
        .header("xi-api-key", api_key.trim())
        .send()
        .await
        .map_err(|e| format!("Gagal terhubung ke ElevenLabs: {e}"))?;

    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        return Err(format!("ElevenLabs menolak permintaan voices (HTTP {code}). Periksa API key."));
    }

    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("Format respons ElevenLabs tidak valid: {e}"))?;

    let voices = body
        .get("voices")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let voice_id = item.get("voice_id")?.as_str()?.to_string();
                    let name = item.get("name")?.as_str()?.to_string();
                    let category = item
                        .get("category")
                        .and_then(|v| v.as_str())
                        .unwrap_or("premade")
                        .to_string();
                    let accent = item
                        .get("labels")
                        .and_then(|l| l.get("accent"))
                        .and_then(|a| a.as_str())
                        .map(str::to_string);
                    let description = item
                        .get("labels")
                        .and_then(|l| l.get("description"))
                        .and_then(|d| d.as_str())
                        .map(str::to_string);
                    Some(ElevenLabsVoiceItem {
                        voice_id,
                        name,
                        category,
                        accent,
                        description,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Ok(voices)
}

#[tauri::command]
pub async fn elevenlabs_get_subscription(
    state: State<'_, AppState>,
    ai_gateway: State<'_, Arc<AIGateway>>,
) -> Result<ElevenLabsSubscriptionInfo, String> {
    let store = EncryptedVaultStore::new(&state.app_data_dir);
    let Some(api_key) = store
        .get_secret(ELEVENLABS_SECRET_KEY)?
        .filter(|s| !s.trim().is_empty())
    else {
        return Ok(ElevenLabsSubscriptionInfo {
            configured: false,
            tier: "not_configured".to_string(),
            character_count: 0,
            character_limit: 0,
            remaining_characters: 0,
            next_reset_unix: None,
        });
    };

    let resp = ai_gateway
        .http_client()
        .get("https://api.elevenlabs.io/v1/user/subscription")
        .timeout(std::time::Duration::from_secs(10))
        .header("xi-api-key", api_key.trim())
        .send()
        .await
        .map_err(|e| format!("Gagal mengecek kuota ElevenLabs: {e}"))?;

    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        return Err(format!("ElevenLabs subscription check gagal (HTTP {code})."));
    }

    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("Respons subscription tidak valid: {e}"))?;

    let tier = body
        .get("tier")
        .and_then(|v| v.as_str())
        .unwrap_or("free")
        .to_string();
    let count = body
        .get("character_count")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let limit = body
        .get("character_limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let next_reset_unix = body
        .get("next_character_count_reset_unix")
        .and_then(|v| v.as_i64());

    Ok(ElevenLabsSubscriptionInfo {
        configured: true,
        tier,
        character_count: count,
        character_limit: limit,
        remaining_characters: limit.saturating_sub(count),
        next_reset_unix,
    })
}

#[tauri::command]
pub async fn voice_speak_elevenlabs(
    text: String,
    voice_id: String,
    model_id: Option<String>,
    stability: Option<f64>,
    similarity_boost: Option<f64>,
    locale: Option<String>,
    rate: Option<f64>,
    enqueue: Option<bool>,
    fallback_to_macos: Option<bool>,
    state: State<'_, AppState>,
    ai_gateway: State<'_, Arc<AIGateway>>,
) -> Result<ElevenLabsSpeakOutcome, String> {
    use base64::Engine as _;

    let cleaned = sanitize_text_for_tts(&text);
    if cleaned.is_empty() {
        return Ok(ElevenLabsSpeakOutcome {
            engine_used: "elevenlabs".to_string(),
            fallback_reason: None,
        });
    }

    let allow_fallback = fallback_to_macos.unwrap_or(true);
    let do_enqueue = enqueue.unwrap_or(false);
    let loc = locale.unwrap_or_else(|| "id-ID".to_string());
    let tts_rate = rate.unwrap_or(1.03).clamp(0.75, 1.45);

    let fallback_speak = |reason: String| -> Result<ElevenLabsSpeakOutcome, String> {
        if !allow_fallback {
            return Err(reason);
        }
        crate::native::macos_bridge::voice_speak_text(&cleaned, &loc, tts_rate, do_enqueue)?;
        Ok(ElevenLabsSpeakOutcome {
            engine_used: "macos_fallback".to_string(),
            fallback_reason: Some(reason),
        })
    };

    let store = EncryptedVaultStore::new(&state.app_data_dir);
    let api_key = match store.get_secret(ELEVENLABS_SECRET_KEY) {
        Ok(Some(k)) if !k.trim().is_empty() => k.trim().to_string(),
        _ => return fallback_speak("ElevenLabs API key belum diatur.".to_string()),
    };

    let vid = voice_id.trim();
    if vid.is_empty() {
        return fallback_speak("Voice ID ElevenLabs belum dipilih.".to_string());
    }

    let model = model_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("eleven_flash_v2_5");

    let url = format!(
        "https://api.elevenlabs.io/v1/text-to-speech/{vid}?output_format=mp3_44100_128"
    );
    let payload = serde_json::json!({
        "text": cleaned,
        "model_id": model,
        "voice_settings": {
            "stability": stability.unwrap_or(0.5).clamp(0.0, 1.0),
            "similarity_boost": similarity_boost.unwrap_or(0.75).clamp(0.0, 1.0)
        }
    });

    let resp = match ai_gateway
        .http_client()
        .post(&url)
        .timeout(std::time::Duration::from_secs(18))
        .header("xi-api-key", &api_key)
        .header("Accept", "audio/mpeg")
        .json(&payload)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return fallback_speak(format!("Koneksi ElevenLabs gagal: {e}")),
    };

    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let detail = resp.text().await.unwrap_or_default();
        let short_detail: String = detail.chars().take(120).collect();
        return fallback_speak(format!("ElevenLabs HTTP {code}: {short_detail}"));
    }

    let bytes = match resp.bytes().await {
        Ok(b) if !b.is_empty() => b,
        Ok(_) => return fallback_speak("ElevenLabs mengembalikan audio kosong.".to_string()),
        Err(e) => return fallback_speak(format!("Gagal membaca audio ElevenLabs: {e}")),
    };

    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    if let Err(e) = crate::native::macos_bridge::voice_play_audio_base64(&b64, do_enqueue) {
        return fallback_speak(e);
    }

    Ok(ElevenLabsSpeakOutcome {
        engine_used: "elevenlabs".to_string(),
        fallback_reason: None,
    })
}

// Mendeteksi balasan asisten palsu akibat bentrok prompt proxy (mis. "tidak bisa mengubah identitasku menjadi GPT-5.5")
// agar tidak meracuni konteks percakapan dan memicu loop penolakan di giliran berikutnya.
fn is_spurious_proxy_identity_refusal(role: &str, content: &str) -> bool {
    if role != "assistant" {
        return false;
    }
    let lower = content.to_lowercase();
    (lower.contains("mengubah identitasku") || lower.contains("change my identity"))
        && (lower.contains("gpt-")
            || lower.contains("model lain")
            || lower.contains("mengklaim diri")
            || lower.contains("another model"))
}

// Memuat riwayat pesan percakapan dari SQLite secara kronologis tanpa duplikasi
fn load_conversation_history(
    database: &Database,
    conversation_id: &str,
) -> Result<Vec<AIMessage>, String> {
    if conversation_id.trim().is_empty() {
        return Err("Conversation ID cannot be empty".to_string());
    }

    let messages = message::list(database, conversation_id.to_string())?;
    if messages.is_empty() {
        return Err("Conversation not found or has no messages".to_string());
    }

    Ok(messages
        .into_iter()
        .filter(|item| !is_spurious_proxy_identity_refusal(&item.role, &item.content))
        .map(|item| AIMessage {
            role: item.role,
            content: item.content,
        })
        .collect())
}

const HISTORY_MAX_MESSAGES: usize = 16;
const HISTORY_MAX_CHARS: usize = 48_000;
const HISTORY_RECENT_FULL_TURNS: usize = 4;
const HISTORY_OLD_MSG_MAX_CHARS: usize = 1_500;
const HISTORY_SUMMARY_LINE_CHARS: usize = 140;
const HISTORY_SUMMARY_MAX_CHARS: usize = 2_400;

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut iter = text.char_indices();
    if let Some((idx, _)) = iter.nth(max_chars) {
        let mut out = text[..idx].trim_end().to_string();
        out.push('…');
        out
    } else {
        text.to_string()
    }
}

/// Membatasi riwayat chat yang dikirim ke AI dengan sliding window, batas karakter,
/// pemangkasan pesan lama yang terlalu panjang, dan ringkasan deterministik untuk pesan yang terpotong.
fn compact_conversation_history(history: Vec<AIMessage>) -> (Vec<AIMessage>, Option<String>) {
    let non_system: Vec<AIMessage> = history
        .into_iter()
        .filter(|m| m.role != "system")
        .collect();

    let total = non_system.len();
    if total == 0 {
        return (non_system, None);
    }

    let recent_full_start = total.saturating_sub(HISTORY_RECENT_FULL_TURNS);
    let mut kept_rev: Vec<AIMessage> = Vec::with_capacity(total.min(HISTORY_MAX_MESSAGES));
    let mut used_chars: usize = 0;

    for (idx, mut msg) in non_system.iter().cloned().enumerate().rev() {
        let is_recent_full = idx >= recent_full_start;
        if !is_recent_full && msg.content.chars().count() > HISTORY_OLD_MSG_MAX_CHARS {
            let trimmed = truncate_chars(&msg.content, HISTORY_OLD_MSG_MAX_CHARS);
            msg.content = format!("{trimmed}\n[truncated earlier message]");
        }

        let msg_chars = msg.content.chars().count();
        let must_keep = kept_rev.len() < 2;
        if !must_keep
            && (kept_rev.len() >= HISTORY_MAX_MESSAGES
                || used_chars.saturating_add(msg_chars) > HISTORY_MAX_CHARS)
        {
            break;
        }

        used_chars = used_chars.saturating_add(msg_chars);
        kept_rev.push(msg);
    }

    kept_rev.reverse();
    let dropped_count = total.saturating_sub(kept_rev.len());
    if dropped_count == 0 {
        return (kept_rev, None);
    }

    let mut summary_lines: Vec<String> = Vec::new();
    let mut summary_chars: usize = 0;
    for msg in non_system.iter().take(dropped_count) {
        let compact_line = msg
            .content
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if compact_line.is_empty() {
            continue;
        }
        let role_tag = if msg.role == "assistant" { "Assistant" } else { "User" };
        let snippet = truncate_chars(&compact_line, HISTORY_SUMMARY_LINE_CHARS);
        let line = format!("- {role_tag}: {snippet}");
        let line_len = line.chars().count() + 1;
        if summary_chars.saturating_add(line_len) > HISTORY_SUMMARY_MAX_CHARS {
            break;
        }
        summary_chars = summary_chars.saturating_add(line_len);
        summary_lines.push(line);
    }

    let summary_block = if summary_lines.is_empty() {
        None
    } else {
        Some(format!(
            "Earlier Conversation Summary ({dropped_count} older messages compacted to save context):\n{}",
            summary_lines.join("\n")
        ))
    };

    (kept_rev, summary_block)
}

// Menyusun payload pesan lengkap (identitas sistem AERA + preferensi pengguna + memori relevan + riwayat kronologis SQLite)
fn build_request_messages(
    database: &Database,
    conversation_id: &str,
) -> Result<Vec<AIMessage>, String> {
    let raw_history = load_conversation_history(database, conversation_id)?;
    let (history, compacted_summary) = compact_conversation_history(raw_history);
    let user_preferences = preferences::load(database)?;

    let latest_user_query = history
        .iter()
        .rev()
        .find(|msg| msg.role == "user")
        .map(|msg| msg.content.as_str())
        .unwrap_or("");

    let always_recall = ai_memory::is_always_recall_memory_enabled(database);
    let relevant_memories =
        ai_memory::retrieve_memories_for_turn(database, latest_user_query, always_recall)?;

    let mut built =
        identity::with_system_context(history.clone(), &user_preferences, &relevant_memories);

    if let Some(summary) = compacted_summary {
        if let Some(sys_msg) = built.first_mut().filter(|m| m.role == "system") {
            sys_msg.content.push_str("\n\n");
            sys_msg.content.push_str(&summary);
        }
    }

    // Selalu sertakan tanggal & waktu lokal aktual dari jam sistem Mac pengguna pada setiap percakapan
    if let Some(sys_msg) = built.first_mut().filter(|m| m.role == "system") {
        let local_now = chrono::Local::now();
        let utc_now = chrono::Utc::now();
        let time_block = format!(
            "Current System Date & Time (User's Local Mac Clock):\n\
             - Local Date: {}\n\
             - Local Time: {} (UTC offset {})\n\
             - Local RFC3339: {}\n\
             - UTC RFC3339: {}\n\
             Use this exact local date and time whenever the user asks about the current date/time or refers to relative dates like 'hari ini', 'besok', 'today', or 'tomorrow'.",
            local_now.format("%A, %Y-%m-%d"),
            local_now.format("%H:%M:%S"),
            local_now.format("%:z"),
            local_now.to_rfc3339(),
            utc_now.to_rfc3339(),
        );
        sys_msg.content.push_str("\n\n");
        sys_msg.content.push_str(&time_block);
    }

    if let Ok(outcome) = crate::productivity::chat_orchestrator::orchestrate_chat_productivity_turn(
        database,
        conversation_id,
        &history,
    ) {
        if let Some(prod_block) = outcome.context_prompt_block {
            if let Some(sys_msg) = built.first_mut().filter(|m| m.role == "system") {
                sys_msg.content.push_str("\n\n");
                sys_msg.content.push_str(&prod_block);
            }
        }
    }

    Ok(built)
}

// Mengekstrak kandidat memori dari pesan user terakhir tanpa memengaruhi hasil respons AI
fn extract_memories_for_latest_user_turn(
    database: &Database,
    conversation_id: &str,
) -> Vec<ai_memory::MemoryUpdateSummary> {
    if let Ok(saved_messages) = message::list(database, conversation_id.to_string()) {
        if let Some(last_user) = saved_messages.iter().rev().find(|m| m.role == "user") {
            if let Ok(updates) = ai_memory::extract_and_store_with_updates(
                database,
                conversation_id,
                &last_user.id,
                &last_user.content,
            ) {
                return updates;
            }
        }
    }
    Vec::new()
}

// Menyusun AIRequest agar jalur streaming dan non-streaming selalu menyertakan system prompt AERA
fn build_ai_request(messages: Vec<AIMessage>, model: String) -> AIRequest {
    AIRequest::new(messages, model)
}

fn build_ai_request_with_attachments(
    messages: Vec<AIMessage>,
    model: String,
    attachments: Vec<AIFileAttachment>,
) -> AIRequest {
    AIRequest::new(messages, model).with_attachments(attachments)
}

fn load_cached_models_for_variant_entry(
    database: &Database,
    variant: &ProviderVariantRecord,
    available: bool,
) -> Vec<ModelCatalogEntry> {
    let cache_key = variant_models_cache_setting_key(&variant.id);
    let cached: Vec<String> = settings::get(database, &cache_key)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    let has_refreshed = !cached.is_empty();
    catalog::build_variant_catalog(
        &variant.provider_id,
        &variant.id,
        &cached,
        has_refreshed,
        available,
    )
    .unwrap_or_default()
}

fn resolve_turn_file_context(
    database: &Database,
    app_data_dir: Option<&Path>,
    conversation_id: &str,
    explicit_file_ids: Option<&[String]>,
) -> (
    Vec<ConversationFileEntry>,
    Vec<FileRecord>,
    Vec<AttachmentRoutingContext>,
) {
    let conv_files =
        file_repo::list_conversation_files(database, conversation_id).unwrap_or_default();

    let active_records: Vec<FileRecord> = if let Some(ids) = explicit_file_ids {
        let mut recs = Vec::new();
        for fid in ids {
            if let Ok(Some(rec)) = file_repo::get_file(database, fid) {
                recs.push(rec);
            }
        }
        recs
    } else {
        // Check if the latest user message in this conversation has directly linked attachments
        let latest_user_msg_id = message::list(database, conversation_id.to_string())
            .ok()
            .and_then(|msgs| {
                msgs.into_iter()
                    .rev()
                    .find(|m| m.role == "user")
                    .map(|m| m.id)
            });
        if let Some(uid) = latest_user_msg_id {
            conv_files
                .iter()
                .filter(|entry| {
                    entry.link_role == "attachment"
                        && entry.message_id.as_deref() == Some(uid.as_str())
                })
                .map(|entry| entry.file.clone())
                .collect()
        } else {
            Vec::new()
        }
    };

    let routing_contexts: Vec<AttachmentRoutingContext> = active_records
        .iter()
        .map(|rec| {
            let has_adapted_text = if rec.category == "image" || rec.mime_type.starts_with("image/")
            {
                false
            } else if rec.mime_type.eq_ignore_ascii_case("application/pdf") {
                app_data_dir
                    .and_then(|dir| file_storage::read_file_bytes(database, dir, &rec.id).ok())
                    .and_then(|(_, bytes)| {
                        file_adapters::extract_document_representation(
                            &rec.extension,
                            &rec.mime_type,
                            &bytes,
                            1_500,
                            Some((1, 2)),
                        )
                        .ok()
                    })
                    .map(|doc| {
                        !doc.text.contains("No embedded text layer detected")
                            && !doc.text.trim().is_empty()
                    })
                    .unwrap_or(false)
            } else {
                true
            };

            AttachmentRoutingContext {
                mime_type: rec.mime_type.clone(),
                category: rec.category.clone(),
                size_bytes: rec.size_bytes,
                page_count: rec.page_count,
                sheet_count: rec.sheet_count,
                has_adapted_text,
            }
        })
        .collect();

    (conv_files, active_records, routing_contexts)
}

fn prepare_multimodal_attachments(
    database: &Database,
    app_data_dir: Option<&Path>,
    records: &[FileRecord],
    capabilities: &ProviderCapabilities,
) -> Vec<AIFileAttachment> {
    let Some(dir) = app_data_dir else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for rec in records {
        let Ok((_, bytes)) = file_storage::read_file_bytes(database, dir, &rec.id) else {
            continue;
        };

        let is_image = rec.category == "image" || rec.mime_type.starts_with("image/");
        let is_pdf = rec.mime_type.eq_ignore_ascii_case("application/pdf");

        let inline_base64 = if is_image && capabilities.image_input {
            Some(file_adapters::encode_base64(&bytes))
        } else if is_pdf && capabilities.pdf_input && bytes.len() <= 10 * 1024 * 1024 {
            Some(file_adapters::encode_base64(&bytes))
        } else {
            None
        };

        let adapted_text = if is_image {
            Some(format!(
                "[Attached image: {} ({}, {} bytes, file_id={})]",
                rec.display_name, rec.mime_type, rec.size_bytes, rec.id
            ))
        } else if is_pdf && inline_base64.is_some() {
            // Native PDF binary is attached; also include deterministic pixel color & font summary
            let visual_note = file_adapters::summarize_pdf_visual_metadata(&bytes, &[1, 2, 3])
                .map(|s| format!("\n{s}"))
                .unwrap_or_default();
            Some(format!(
                "[Attached PDF sent natively: {} ({} bytes, pages={:?}, file_id={})]{}",
                rec.display_name, rec.size_bytes, rec.page_count, rec.id, visual_note
            ))
        } else {
            file_adapters::extract_document_representation(
                &rec.extension,
                &rec.mime_type,
                &bytes,
                22_000,
                None,
            )
            .ok()
            .map(|doc| {
                wrap_untrusted_file_content(
                    &rec.id,
                    &rec.display_name,
                    &format!("Provenance: {}\n\n{}", doc.provenance_note, doc.text),
                )
            })
        };

        let should_render_pdf_vision_pages = is_pdf
            && inline_base64.is_none()
            && capabilities.image_input
            && bytes.len() <= 25 * 1024 * 1024;

        out.push(AIFileAttachment {
            file_id: rec.id.clone(),
            filename: rec.display_name.clone(),
            mime_type: rec.mime_type.clone(),
            category: rec.category.clone(),
            inline_base64,
            adapted_text,
        });

        // For vision models without native PDF binary input (e.g. OpenAI / TokenMurah vision),
        // render up to the first 4 PDF pages via macOS PDFKit so the model genuinely sees colors, layout & illustrations.
        if should_render_pdf_vision_pages {
            let stored_path = file_storage::get_stored_file_path(database, dir, &rec.id)
                .ok()
                .map(|(_, p)| p);
            let path_str = stored_path.as_deref().and_then(|p| p.to_str());
            let fallback_b64 = if path_str.is_none() {
                Some(file_adapters::encode_base64(&bytes))
            } else {
                None
            };
            if let Ok(vis) = crate::native::macos_bridge::inspect_and_render_pdf(
                path_str,
                fallback_b64.as_deref(),
                &[1, 2, 3, 4],
                1080,
                true,
            ) {
                for page in vis.rendered_pages {
                    if let Some(png_b64) = page.png_base64 {
                        let accents = if page.accent_colors.is_empty() {
                            "none".to_string()
                        } else {
                            page.accent_colors.join(", ")
                        };
                        out.push(AIFileAttachment {
                            file_id: format!("{}#page-{}", rec.id, page.page_number),
                            filename: format!(
                                "{} (Page {} visual preview)",
                                rec.display_name, page.page_number
                            ),
                            mime_type: "image/png".to_string(),
                            category: "image".to_string(),
                            inline_base64: Some(png_b64),
                            adapted_text: Some(format!(
                                "[Rendered visual preview of PDF '{}' Page {} ({}x{} px, dominant_bg={}, accents={})]",
                                rec.display_name,
                                page.page_number,
                                page.width,
                                page.height,
                                page.dominant_bg_hex,
                                accents
                            )),
                        });
                    }
                }
            }
        }
    }
    out
}

fn describe_tool_activity(tool_name: &str, arguments: &serde_json::Value) -> String {
    match tool_name {
        "web_search" => {
            if let Some(q) = arguments
                .get("query")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let short: String = q.chars().take(42).collect();
                format!("Searching the web for \"{short}\"")
            } else {
                "Searching the web".to_string()
            }
        }
        "fetch_webpage" => {
            if let Some(url) = arguments.get("url").and_then(|v| v.as_str()) {
                let host = url
                    .trim()
                    .trim_start_matches("https://")
                    .trim_start_matches("http://")
                    .split('/')
                    .next()
                    .unwrap_or("")
                    .trim_start_matches("www.");
                if !host.is_empty() {
                    return format!("Reading {host}");
                }
            }
            "Reading website".to_string()
        }
        "inspect_pdf_visuals" => "Inspecting PDF visuals & colors".to_string(),
        "inspect_pptx_template" => "Inspecting presentation template".to_string(),
        "analyze_document" | "inspect_attachment" | "get_file_metadata" => {
            "Analyzing document".to_string()
        }
        "search_document" => "Searching document".to_string(),
        "compare_documents" => "Comparing documents".to_string(),
        "inspect_spreadsheet" | "analyze_spreadsheet" => "Analyzing spreadsheet".to_string(),
        "create_presentation" => "Creating presentation".to_string(),
        "run_pptx_python" => "Building custom slides with Python".to_string(),
        "list_report_templates" => "Checking saved report templates".to_string(),
        "inspect_report_template" => "Inspecting report template".to_string(),
        "run_docx_python" => "Generating Word report".to_string(),
        "run_pdf_python" => "Generating PDF report".to_string(),
        "create_document" | "export_pdf" => "Creating document".to_string(),
        "create_spreadsheet" => "Creating spreadsheet".to_string(),
        "generate_image" => "Generating image".to_string(),
        "search_web_images" => "Searching reference images".to_string(),
        "set_timer" => "Setting timer".to_string(),
        "set_alarm" => "Setting alarm".to_string(),
        "list_timers_alarms" => "Checking timers & alarms".to_string(),
        "cancel_timer_alarm" => "Cancelling timer/alarm".to_string(),
        "save_memory" | "update_memory" | "delete_memory" => "Updating memory".to_string(),
        "list_notes" | "search_notes" | "get_note" => "Checking notes".to_string(),
        "create_note" | "update_note" | "delete_note" | "convert_note_to_task" => {
            "Updating notes".to_string()
        }
        _ => "Processing tool".to_string(),
    }
}

/// Runs AI-directed file tools emitted in `<aera_tool_call>...</aera_tool_call>` blocks
fn response_claims_file_generation(text: &str) -> bool {
    if text.contains("<aera_grill_question>") || text.contains("<aera_grill_ready>") {
        return false;
    }
    let lower = text.to_lowercase();
    let mentions_tool_name = [
        "create_html",
        "create_document",
        "export_pdf",
        "create_spreadsheet",
        "create_presentation",
        "run_docx_python",
        "run_pdf_python",
        "run_pptx_python",
        "generate_image",
    ]
    .iter()
    .any(|t| lower.contains(t));
    if mentions_tool_name {
        return true;
    }
    let claims_created = [
        "sudah aku buatkan",
        "sudah kubuatkan",
        "sudah saya buatkan",
        "sudah dibuatkan",
        "sudah jadi",
        "ini dia file",
        "berikut file",
        "file yang sudah aku buat",
        "langsung buatkan file",
        "i've created the file",
        "i have created the file",
        "here is the file",
    ]
    .iter()
    .any(|p| lower.contains(p));
    claims_created
        && [
            ".html", ".docx", ".pdf", ".pptx", ".xlsx", ".csv", ".png", "file ",
        ]
        .iter()
        .any(|ext| lower.contains(ext))
}

/// with up to `MAX_FILE_TOOL_STEPS` multi-step execution and optional follow-up synthesis.
#[allow(clippy::too_many_arguments)]
async fn execute_ai_file_tool_loop<S>(
    database: &Database,
    app_data_dir: Option<&Path>,
    gateway: &AIGateway,
    credentials: &dyn CredentialStore,
    primary_bound: &VariantBoundProvider,
    model_id: &str,
    provider_id: &str,
    conversation_id: &str,
    base_messages: &[AIMessage],
    initial_response: AIResponse,
    initial_memory_updates: Vec<ai_memory::MemoryUpdateSummary>,
    mut on_status: S,
) -> AIResponse
where
    S: FnMut(&str),
{
    let mut response = initial_response;
    let mut generated_files: Vec<FileRecord> = Vec::new();
    let mut memory_updates: Vec<ai_memory::MemoryUpdateSummary> = initial_memory_updates;
    let mut notes_mutated = false;
    let mut messages = base_messages.to_vec();
    let web_enabled = web_tools::is_web_access_enabled(database);

    let mut step = 0usize;
    let mut last_tool_summaries: Vec<String> = Vec::new();
    while step < file_tools::MAX_FILE_TOOL_STEPS {
        let (mut clean_text, mut calls, malformed_diags) =
            file_tools::extract_tool_calls_with_diagnostics(&response.content);
        if calls.is_empty() {
            let recent_user_texts: Vec<&str> = base_messages
                .iter()
                .rev()
                .filter(|m| m.role == "user")
                .take(3)
                .map(|m| m.content.as_str())
                .collect();
            if file_tools::is_html_generation_request(&recent_user_texts) {
                if let Some((recovered_clean, recovered_call)) =
                    file_tools::recover_fenced_html_tool_call(&response.content)
                {
                    clean_text = recovered_clean;
                    calls.push(recovered_call);
                }
            }
        }
        if calls.is_empty() {
            if !malformed_diags.is_empty() && step < 2 {
                // Jika jawaban terlihat sudah lengkap dan bukan kegagalan tool generator file/gambar,
                // pertahankan jawaban yang sudah ter-stream agar tidak tertimpa permintaan maaf retry.
                let has_substantial_answer = clean_text.trim().chars().count() >= 40;
                let mentions_file_gen_tool = response.content.contains("run_docx_python")
                    || response.content.contains("run_pdf_python")
                    || response.content.contains("run_pptx_python")
                    || response.content.contains("generate_image")
                    || response.content.contains("<aera_python_code>");
                if has_substantial_answer && !mentions_file_gen_tool {
                    eprintln!(
                        "[aera-ai] Ignoring non-critical malformed tool call to preserve streamed answer: {}",
                        malformed_diags.join(" | ")
                    );
                    response.content = clean_text;
                    break;
                }
                step += 1;
                on_status("Fixing tool call format");
                messages.push(AIMessage {
                    role: "assistant".to_string(),
                    content: if clean_text.is_empty() {
                        "Preparing tool call...".to_string()
                    } else {
                        clean_text.clone()
                    },
                });
                messages.push(AIMessage {
                    role: "user".to_string(),
                    content: format!(
                        "[AERA TOOL PARSE ERROR — Your previous tool call could not be executed because: {}. \
                         Fix it now and re-emit the tool call WITHOUT wrapping it in markdown ```xml fences. \
                         For `run_docx_python`, `run_pdf_python`, or `run_pptx_python`, put ONLY the metadata JSON inside \
                         `<aera_tool_call>{{\"tool_name\":\"run_docx_python\",\"arguments\":{{\"title\":\"...\",\"filename\":\"...\",\"template_file_id\":\"...\",\"also_export_pdf\":false}}}}</aera_tool_call>` \
                         and put the raw Python code immediately after inside `<aera_python_code>\\n...\\n</aera_python_code>` so no JSON escaping is needed. \
                         Keep the script concise and complete so it does not get truncated.]",
                        malformed_diags.join(" | ")
                    ),
                });
                let retry_req = build_ai_request(messages.clone(), model_id.to_string());
                match gateway
                    .generate_with_provider(primary_bound, retry_req)
                    .await
                {
                    Ok(next_resp) => {
                        response.content = next_resp.content;
                        continue;
                    }
                    Err(_) => break,
                }
            }
            if generated_files.is_empty()
                && step < 2
                && response_claims_file_generation(&response.content)
            {
                step += 1;
                on_status("Membuat file...");
                messages.push(AIMessage {
                    role: "assistant".to_string(),
                    content: response.content.clone(),
                });
                messages.push(AIMessage {
                    role: "user".to_string(),
                    content: "[AERA SYSTEM ENFORCEMENT — Your previous reply claimed you created or are creating a file, \
                              but NO `<aera_tool_call>` tag was emitted, so NO file was actually created! \
                              NEVER claim a file was created without emitting `<aera_tool_call>` in the exact same response. \
                              Emit `<aera_tool_call>` NOW to actually create the file (for HTML, use \
                              `<aera_tool_call>{\"tool_name\": \"create_html\", \"arguments\": {\"title\": \"...\", \"filename\": \"page.html\"}}</aera_tool_call>` \
                              followed immediately by `<aera_html_code>\\n<!DOCTYPE html>...\\n</aera_html_code>`).]"
                        .to_string(),
                });
                let retry_req = build_ai_request(messages.clone(), model_id.to_string());
                match gateway
                    .generate_with_provider(primary_bound, retry_req)
                    .await
                {
                    Ok(next_resp) => {
                        response.content = next_resp.content;
                        continue;
                    }
                    Err(_) => break,
                }
            }
            break;
        }
        step += 1;

        let mut tool_summaries: Vec<String> = Vec::new();
        let mut had_read_tool = false;
        let mut had_successful_read_tool = false;
        let mut had_file_gen_error = false;
        let ctx = file_tools::FileToolContext {
            conversation_id: Some(conversation_id.to_string()),
            message_id: None,
            model_used: Some(model_id.to_string()),
            provider_used: Some(provider_id.to_string()),
        };

        for call in calls.into_iter().take(file_tools::MAX_FILE_TOOL_STEPS) {
            let activity = describe_tool_activity(&call.tool_name, &call.arguments);
            on_status(&activity);

            if crate::productivity::timers::is_timer_tool_name(&call.tool_name) {
                let (res, _mutated) =
                    crate::productivity::timers::execute_timer_tool(database, &call);
                if matches!(
                    res.risk_level,
                    crate::productivity::tools::ToolRiskLevel::Read
                ) {
                    had_read_tool = true;
                    if res.ok {
                        had_successful_read_tool = true;
                    }
                }
                let payload_str = serde_json::to_string(&res.data).unwrap_or_default();
                let bounded_payload: String = payload_str.chars().take(8_000).collect();
                tool_summaries.push(format!(
                    "Tool `{}` (ok={}): {}\nData: {}",
                    res.tool_name, res.ok, res.summary, bounded_payload
                ));
                continue;
            }

            if crate::productivity::notes_tools::is_note_tool_name(&call.tool_name) {
                let (res, mutated) =
                    crate::productivity::notes_tools::execute_note_tool(database, &call);
                if mutated {
                    notes_mutated = true;
                }
                if matches!(
                    res.risk_level,
                    crate::productivity::tools::ToolRiskLevel::Read
                ) {
                    had_read_tool = true;
                    if res.ok {
                        had_successful_read_tool = true;
                    }
                }
                let payload_str = serde_json::to_string(&res.data).unwrap_or_default();
                let bounded_payload: String = payload_str.chars().take(18_000).collect();
                tool_summaries.push(format!(
                    "Tool `{}` (ok={}): {}\nData: {}",
                    res.tool_name, res.ok, res.summary, bounded_payload
                ));
                continue;
            }

            if ai_memory::is_memory_tool_name(&call.tool_name) {
                let (res, maybe_update) =
                    ai_memory::execute_memory_tool(database, conversation_id, &call);
                if let Some(upd) = maybe_update {
                    if !memory_updates
                        .iter()
                        .any(|m| m.id == upd.id && m.action == upd.action)
                    {
                        memory_updates.push(upd);
                    }
                }
                tool_summaries.push(format!(
                    "Tool `{}` (ok={}): {}",
                    res.tool_name, res.ok, res.summary
                ));
                continue;
            }

            if web_tools::is_web_tool_name(&call.tool_name) {
                if !web_enabled {
                    tool_summaries.push(format!(
                        "Tool `{}` (ok=false): On-demand web access is disabled in Settings.",
                        call.tool_name
                    ));
                    if clean_text.trim().chars().count() < 40 {
                        had_read_tool = true;
                    }
                    continue;
                }
                let res = web_tools::execute_web_tool(
                    gateway.http_client(),
                    database,
                    credentials,
                    &call,
                )
                .await;
                had_read_tool = true;
                if res.ok {
                    had_successful_read_tool = true;
                }
                let payload_str = serde_json::to_string(&res.data).unwrap_or_default();
                let bounded_payload: String = payload_str.chars().take(18_000).collect();
                tool_summaries.push(format!(
                    "Tool `{}` (ok={}): {}\nError: {}\nData: {}",
                    res.tool_name,
                    res.ok,
                    res.summary,
                    res.error.as_deref().unwrap_or("none"),
                    bounded_payload
                ));
                continue;
            }

            if !file_tools::is_file_tool_name(&call.tool_name) {
                continue;
            }
            let Some(dir) = app_data_dir else {
                continue;
            };
            if call.tool_name == "generate_image" {
                match serde_json::from_value::<file_image_gen::ImageGenerationSpec>(
                    call.arguments.clone(),
                ) {
                    Ok(img_spec) => {
                        match file_image_gen::generate_and_store_image(
                            database,
                            dir,
                            gateway.http_client(),
                            credentials,
                            &img_spec,
                            Some(conversation_id),
                            None,
                        )
                        .await
                        {
                            Ok(outcome) => {
                                tool_summaries.push(format!(
                                    "Tool `generate_image` (ok=true): Generated '{}' via {} ({})",
                                    outcome.file.display_name,
                                    outcome.provider_used,
                                    outcome.model_used
                                ));
                                generated_files.push(outcome.file);
                            }
                            Err(err) => {
                                tool_summaries
                                    .push(format!("Tool `generate_image` (ok=false): {}", err));
                            }
                        }
                    }
                    Err(err) => {
                        tool_summaries.push(format!(
                            "Tool `generate_image` (ok=false): Invalid image prompt arguments: {err}"
                        ));
                    }
                }
                continue;
            }
            if call.tool_name == "run_docx_python" {
                let venv_python = dir.join("python-reports-venv").join("bin").join("python3");
                if !venv_python.exists() {
                    on_status("Setting up Python report engine");
                }
                match serde_json::from_value::<crate::files::python_reports::PythonDocxSpec>(
                    call.arguments.clone(),
                ) {
                    Ok(py_spec) => {
                        on_status(if py_spec.also_export_pdf {
                            "Generating Word & PDF report"
                        } else {
                            "Generating Word report"
                        });
                        match crate::files::python_reports::generate_docx_with_python(
                            database,
                            dir,
                            &py_spec,
                            Some(conversation_id),
                            None,
                            Some(model_id),
                            Some(provider_id),
                        ) {
                            Ok(outcome) => {
                                let mut names = vec![outcome.primary_file.display_name.clone()];
                                generated_files.push(outcome.primary_file);
                                if let Some(pdf_file) = outcome.secondary_pdf_file {
                                    names.push(pdf_file.display_name.clone());
                                    generated_files.push(pdf_file);
                                }
                                tool_summaries.push(format!(
                                    "Tool `run_docx_python` (ok=true): Generated {} ({})",
                                    names.join(" + "),
                                    outcome.validation_summary
                                ));
                            }
                            Err(err) => {
                                had_read_tool = true;
                                had_file_gen_error = true;
                                tool_summaries
                                    .push(format!("Tool `run_docx_python` (ok=false): {err}"));
                            }
                        }
                    }
                    Err(err) => {
                        had_read_tool = true;
                        had_file_gen_error = true;
                        tool_summaries.push(format!(
                            "Tool `run_docx_python` (ok=false): Invalid arguments: {err}"
                        ));
                    }
                }
                continue;
            }
            if call.tool_name == "run_pdf_python" {
                let venv_python = dir.join("python-reports-venv").join("bin").join("python3");
                if !venv_python.exists() {
                    on_status("Setting up Python report engine");
                }
                match serde_json::from_value::<crate::files::python_reports::PythonPdfSpec>(
                    call.arguments.clone(),
                ) {
                    Ok(py_spec) => {
                        on_status("Generating PDF report");
                        match crate::files::python_reports::generate_pdf_with_python(
                            database,
                            dir,
                            &py_spec,
                            Some(conversation_id),
                            None,
                            Some(model_id),
                            Some(provider_id),
                        ) {
                            Ok(outcome) => {
                                tool_summaries.push(format!(
                                    "Tool `run_pdf_python` (ok=true): Generated '{}' ({})",
                                    outcome.primary_file.display_name, outcome.validation_summary
                                ));
                                generated_files.push(outcome.primary_file);
                            }
                            Err(err) => {
                                had_read_tool = true;
                                had_file_gen_error = true;
                                tool_summaries
                                    .push(format!("Tool `run_pdf_python` (ok=false): {err}"));
                            }
                        }
                    }
                    Err(err) => {
                        had_read_tool = true;
                        had_file_gen_error = true;
                        tool_summaries.push(format!(
                            "Tool `run_pdf_python` (ok=false): Invalid arguments: {err}"
                        ));
                    }
                }
                continue;
            }
            if call.tool_name == "run_pptx_python" {
                let venv_python = dir.join("python-pptx-venv").join("bin").join("python3");
                if !venv_python.exists() {
                    on_status("Setting up Python slide engine");
                }
                match serde_json::from_value::<crate::files::python_pptx::PythonPptxSpec>(
                    call.arguments.clone(),
                ) {
                    Ok(py_spec) => {
                        on_status("Building custom slides with Python");
                        match crate::files::python_pptx::generate_presentation_with_python(
                            database,
                            dir,
                            &py_spec,
                            Some(conversation_id),
                            None,
                            Some(model_id),
                            Some(provider_id),
                        ) {
                            Ok(outcome) => {
                                tool_summaries.push(format!(
                                    "Tool `run_pptx_python` (ok=true): Generated '{}' ({})",
                                    outcome.file.display_name, outcome.validation_summary
                                ));
                                generated_files.push(outcome.file);
                            }
                            Err(err) => {
                                // Feed Python traceback back to AI so it automatically self-heals and retries
                                had_read_tool = true;
                                had_file_gen_error = true;
                                tool_summaries
                                    .push(format!("Tool `run_pptx_python` (ok=false): {err}"));
                            }
                        }
                    }
                    Err(err) => {
                        had_read_tool = true;
                        had_file_gen_error = true;
                        tool_summaries.push(format!(
                            "Tool `run_pptx_python` (ok=false): Invalid arguments: {err}"
                        ));
                    }
                }
                continue;
            }
            let (res, maybe_file) = file_tools::execute_file_tool(database, dir, &call, &ctx);
            if matches!(
                res.risk_level,
                crate::productivity::tools::ToolRiskLevel::Read
            ) {
                had_read_tool = true;
            }
            if let Some(gen_file) = maybe_file {
                generated_files.push(gen_file);
            }
            let payload_str = serde_json::to_string(&res.data).unwrap_or_default();
            let bounded_payload: String = payload_str.chars().take(18_000).collect();
            tool_summaries.push(format!(
                "Tool `{}` (ok={}): {}\nData: {}",
                res.tool_name, res.ok, res.summary, bounded_payload
            ));
        }

        last_tool_summaries = tool_summaries.clone();

        // Jika semua tool non-kritis gagal dan AI sudah men-stream jawaban lengkap,
        // jangan menimpa jawaban tersebut dengan sintesis ulang yang berisi permintaan maaf.
        if had_read_tool
            && !had_successful_read_tool
            && !had_file_gen_error
            && clean_text.trim().chars().count() >= 40
        {
            eprintln!(
                "[aera-ai] Preserving streamed answer after non-critical tool failure: {}",
                tool_summaries.join(" | ")
            );
            response.content = clean_text;
            break;
        }

        if !had_read_tool {
            // Generation-only step finished: clean XML tags and ensure concise confirmation text
            response.content = if clean_text.is_empty() {
                if !generated_files.is_empty() {
                    let names: Vec<&str> = generated_files
                        .iter()
                        .map(|f| f.display_name.as_str())
                        .collect();
                    format!(
                        "I have generated the requested file(s): **{}**. You can preview, open, or save them directly from the card below.",
                        names.join(", ")
                    )
                } else {
                    tool_summaries.join("\n")
                }
            } else {
                clean_text
            };
            break;
        }

        // Read/inspection tool executed: feed tool results back so AI can synthesize final answer or generate a file
        messages.push(AIMessage {
            role: "assistant".to_string(),
            content: if clean_text.is_empty() {
                "Inspecting the requested file data...".to_string()
            } else {
                clean_text.clone()
            },
        });
        messages.push(AIMessage {
            role: "user".to_string(),
            content: format!(
                "[AERA TOOL EXECUTION RESULTS — Use these factual results to answer the user or invoke a file generation tool if requested. Do not re-call the exact same read tool.]\n\n{}",
                tool_summaries.join("\n\n")
            ),
        });

        on_status("Synthesizing answer");
        let follow_req = build_ai_request(messages.clone(), model_id.to_string());
        match gateway
            .generate_with_provider(primary_bound, follow_req)
            .await
        {
            Ok(next_resp) => {
                response.content = next_resp.content;
            }
            Err(_) => {
                response.content = if clean_text.is_empty() {
                    tool_summaries.join("\n")
                } else {
                    clean_text
                };
                break;
            }
        }
    }

    // Strip any stray tool XML if max steps reached; NEVER return an empty assistant string
    let (final_clean, _) = file_tools::extract_tool_calls_from_response(&response.content);
    response.content = final_clean;

    if response.content.trim().is_empty() {
        if !generated_files.is_empty() {
            let names: Vec<&str> = generated_files
                .iter()
                .map(|f| f.display_name.as_str())
                .collect();
            response.content = format!(
                "File sudah berhasil dibuat: **{}**. Kamu bisa preview, buka, atau simpan langsung dari kartu di bawah.",
                names.join(", ")
            );
        } else if !last_tool_summaries.is_empty() {
            // One final plain-text synthesis pass forbidding further tool calls
            messages.push(AIMessage {
                role: "user".to_string(),
                content: "[FINAL RESPONSE REQUIRED — Do NOT emit any <aera_tool_call> tags. Directly explain the tool results or limitations to the user in plain text.]".to_string(),
            });
            on_status("Synthesizing answer");
            let final_req = build_ai_request(messages, model_id.to_string());
            if let Ok(final_resp) = gateway
                .generate_with_provider(primary_bound, final_req)
                .await
            {
                let (plain, _) = file_tools::extract_tool_calls_from_response(&final_resp.content);
                if !plain.trim().is_empty() {
                    response.content = plain;
                }
            }
            if response.content.trim().is_empty() {
                let first_line = last_tool_summaries
                    .first()
                    .and_then(|s| s.lines().next())
                    .unwrap_or("Aksi tool selesai dijalankan tanpa ringkasan teks dari model.");
                response.content = format!(
                    "Aku sudah mencoba memproses permintaan tersebut ({first_line}), namun model tidak mengembalikan penjelasan teks. Coba tanyakan ulang dengan lebih spesifik atau gunakan mode Conversation/Deep."
                );
            }
        }
    }

    if !generated_files.is_empty() {
        response = response.with_generated_files(generated_files);
    }
    if !memory_updates.is_empty() {
        response = response.with_memory_updates(memory_updates);
    }
    if notes_mutated {
        response = response.with_notes_updated(true);
    }

    response
}

// Menjalankan generasi non-streaming berbasis Provider -> Provider Variant -> Credential -> Shared Adapter -> Model
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) async fn execute_non_streaming_with_variants(
    database: &Database,
    gateway: &AIGateway,
    credentials: &dyn CredentialStore,
    conversation_id: &str,
    mode: AIResponseMode,
) -> Result<AIResponse, String> {
    execute_non_streaming_with_variants_and_files(
        database,
        None,
        gateway,
        credentials,
        conversation_id,
        mode,
        None,
        None,
    )
    .await
}

fn prepare_context_refs_for_turn(
    database: &Database,
    attachment_file_ids: Option<&[String]>,
    context_refs: Option<&[ContextRef]>,
) -> (Option<Vec<String>>, String) {
    let (context_block, extra_files) = match context_refs {
        Some(refs) if !refs.is_empty() => context_mentions::resolve_context_refs_for_prompt(database, refs),
        _ => (String::new(), Vec::new()),
    };
    let merged_files = if extra_files.is_empty() {
        attachment_file_ids.map(|s| s.to_vec())
    } else {
        let mut combined = attachment_file_ids.map(|s| s.to_vec()).unwrap_or_default();
        for fid in extra_files {
            if !combined.iter().any(|existing| existing == &fid) {
                combined.push(fid);
            }
        }
        Some(combined)
    };
    (merged_files, context_block)
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn execute_non_streaming_with_variants_and_files(
    database: &Database,
    app_data_dir: Option<&Path>,
    gateway: &AIGateway,
    credentials: &dyn CredentialStore,
    conversation_id: &str,
    mode: AIResponseMode,
    attachment_file_ids: Option<&[String]>,
    context_refs: Option<&[ContextRef]>,
) -> Result<AIResponse, String> {
    let initial_memory_updates = extract_memories_for_latest_user_turn(database, conversation_id);
    let mut messages = build_request_messages(database, conversation_id)?;
    let (merged_attachment_ids, context_block) =
        prepare_context_refs_for_turn(database, attachment_file_ids, context_refs);
    if !context_block.is_empty() {
        if let Some(sys_msg) = messages.first_mut().filter(|m| m.role == "system") {
            sys_msg.content.push_str("\n\n");
            sys_msg.content.push_str(&context_block);
        }
    }

    let latest_user_prompt = messages
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .map(|m| m.content.clone())
        .unwrap_or_default();

    let recent_file_context_text: String = messages
        .iter()
        .filter(|m| m.role != "system")
        .rev()
        .take(6)
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    let (conv_files, active_files, routing_contexts) = resolve_turn_file_context(
        database,
        app_data_dir,
        conversation_id,
        merged_attachment_ids.as_deref(),
    );

    if let Some(file_prompt) =
        file_tools::build_file_workspace_system_prompt(&conv_files, &recent_file_context_text)
    {
        if let Some(sys_msg) = messages.first_mut().filter(|m| m.role == "system") {
            sys_msg.content.push_str("\n\n");
            sys_msg.content.push_str(&file_prompt);
        }
    }

    if let Some(sys_msg) = messages.first_mut().filter(|m| m.role == "system") {
        let web_prompt =
            web_tools::build_web_tools_system_prompt(web_tools::is_web_access_enabled(database));
        sys_msg.content.push_str("\n\n");
        sys_msg.content.push_str(&web_prompt);
        sys_msg.content.push_str("\n\n");
        sys_msg
            .content
            .push_str(&ai_memory::build_memory_tools_system_prompt());
        sys_msg.content.push_str("\n\n");
        sys_msg
            .content
            .push_str(crate::productivity::timers::build_timer_tools_system_prompt());
        sys_msg.content.push_str("\n\n");
        sys_msg
            .content
            .push_str(&crate::productivity::notes_tools::build_notes_tools_system_prompt());
        if mode == AIResponseMode::Quick {
            sys_msg.content.push_str(
                "\n\nQuick Mode: Answer directly, naturally, and concisely without unnecessary preamble.",
            );
        }
    }

    let variants = provider_variant::list(database)?;
    ensure_auto_routing_models_cached(database, gateway, credentials, &variants).await;
    let registry = gateway::build_centralized_registry_with_variants(
        gateway.http_client(),
        &variants,
        credentials,
    )?;

    let config = resolve_effective_routing_config(database, credentials)?;
    let adaptive = adaptive_router::resolve_adaptive_route(
        &config,
        &AdaptiveRoutingInput {
            mode,
            user_prompt: &latest_user_prompt,
            attachments: &routing_contexts,
            require_streaming: false,
            require_tool_calling: !active_files.is_empty(),
        },
        &variants,
        |vid| credentials.has_variant(vid).unwrap_or(false),
        |v| load_cached_models_for_variant_entry(database, v, true),
    )?;
    let resolved = adaptive.resolved;

    registry.validate_capability(
        &resolved.primary_provider,
        ProviderCapability::TextGeneration,
    )?;
    registry.validate_capability(
        &resolved.primary_provider,
        ProviderCapability::SystemInstruction,
    )?;

    let primary_vid = resolved
        .primary_variant_id
        .as_deref()
        .ok_or_else(|| "Primary variant ID is missing.".to_string())?;
    let primary_bound = registry.resolve_variant_provider(primary_vid, credentials)?;
    let primary_attachments = prepare_multimodal_attachments(
        database,
        app_data_dir,
        &active_files,
        &adaptive.primary_capabilities,
    );
    let primary_model_for_tools = resolved.primary_api_model.clone();
    let primary_request = build_ai_request_with_attachments(
        messages.clone(),
        resolved.primary_api_model,
        primary_attachments,
    );

    let fallback_bound: Option<(VariantBoundProvider, AIRequest)> = match &resolved.fallback {
        Some((fb_provider_id, Some(fb_vid), fb_model)) => {
            if registry
                .validate_capability(fb_provider_id, ProviderCapability::TextGeneration)
                .is_ok()
            {
                let fb_caps = catalog::infer_model_capabilities(fb_provider_id, fb_model);
                let fb_atts =
                    prepare_multimodal_attachments(database, app_data_dir, &active_files, &fb_caps);
                registry
                    .resolve_variant_provider(fb_vid, credentials)
                    .ok()
                    .map(|p| {
                        (
                            p,
                            build_ai_request_with_attachments(
                                messages.clone(),
                                fb_model.clone(),
                                fb_atts,
                            ),
                        )
                    })
            } else {
                None
            }
        }
        _ => None,
    };

    match gateway
        .generate_with_fallback(
            &primary_bound,
            fallback_bound.as_ref().map(|(provider, request)| {
                (
                    provider as &dyn crate::ai::providers::AIProvider,
                    request.clone(),
                )
            }),
            primary_request,
        )
        .await
    {
        Ok(mut response) => {
            let mut routing_meta = adaptive.metadata;
            if let Some(meta) = &response.fallback {
                if meta.fallback_used {
                    if let Some((fb_prov, Some(fb_vid), fb_mod)) = &resolved.fallback {
                        record_variant_verification(database, fb_vid, true);
                        routing_meta.actual_provider = fb_prov.clone();
                        routing_meta.actual_variant_id = Some(fb_vid.clone());
                        routing_meta.actual_model = fb_mod.clone();
                        routing_meta.actual_model_display_name =
                            catalog::humanize_model_display_name(fb_prov, fb_mod);
                    }
                } else {
                    record_variant_verification(database, primary_vid, true);
                }
            }
            response = execute_ai_file_tool_loop(
                database,
                app_data_dir,
                gateway,
                credentials,
                &primary_bound,
                &primary_model_for_tools,
                &resolved.primary_provider,
                conversation_id,
                &messages,
                response,
                initial_memory_updates,
                |_| {},
            )
            .await;
            response = response.with_routing(routing_meta);
            Ok(response)
        }
        Err(error) => {
            if error == AIError::Authentication {
                record_variant_verification(database, primary_vid, false);
            }
            Err(format_ai_error(&resolved.primary_provider, &error))
        }
    }
}

// Menjalankan generasi non-streaming terpusat lintas semua provider terdaftar (dipertahankan untuk pengujian registry langsung)
#[allow(dead_code)]
pub(crate) async fn execute_non_streaming_with_registry(
    database: &Database,
    gateway: &AIGateway,
    registry: &ProviderRegistry,
    conversation_id: &str,
    mode: AIResponseMode,
) -> Result<AIResponse, String> {
    extract_memories_for_latest_user_turn(database, conversation_id);
    let messages = build_request_messages(database, conversation_id)?;

    let config = load_effective_routing_config(database)?;
    let resolved = config.resolve_for_mode(mode, |p| registry.is_available(p))?;

    registry.validate_capability(
        &resolved.primary_provider,
        ProviderCapability::TextGeneration,
    )?;
    registry.validate_capability(
        &resolved.primary_provider,
        ProviderCapability::SystemInstruction,
    )?;

    let primary_provider = registry.get(&resolved.primary_provider)?;
    let primary_request = build_ai_request(messages.clone(), resolved.primary_api_model);

    let fallback_pair = match &resolved.fallback {
        Some((fb_provider_id, _, fb_model)) => {
            if registry
                .validate_capability(fb_provider_id, ProviderCapability::TextGeneration)
                .is_ok()
            {
                registry
                    .get(fb_provider_id)
                    .ok()
                    .map(|p| (p, build_ai_request(messages, fb_model.clone())))
            } else {
                None
            }
        }
        None => None,
    };

    match gateway
        .generate_with_fallback(
            primary_provider.as_ref(),
            fallback_pair
                .as_ref()
                .map(|(provider, request)| (provider.as_ref(), request.clone())),
            primary_request,
        )
        .await
    {
        Ok(response) => {
            if let Some(meta) = &response.fallback {
                if meta.fallback_used {
                    if let Some((fb_id, _, _)) = &resolved.fallback {
                        record_provider_verification(database, fb_id, true);
                    }
                } else {
                    record_provider_verification(database, &resolved.primary_provider, true);
                }
            }
            Ok(response)
        }
        Err(error) => {
            if error == AIError::Authentication {
                record_provider_verification(database, &resolved.primary_provider, false);
            }
            Err(format_ai_error(&resolved.primary_provider, &error))
        }
    }
}

#[tauri::command]
pub async fn generate_ai_response(
    conversation_id: String,
    mode: AIResponseMode,
    attachment_file_ids: Option<Vec<String>>,
    context_refs: Option<Vec<ContextRef>>,
    app_state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
) -> Result<AIResponse, String> {
    let store = EncryptedVaultStore::new(&app_state.app_data_dir);
    execute_non_streaming_with_variants_and_files(
        &app_state.database,
        Some(&app_state.app_data_dir),
        gateway.as_ref(),
        &store,
        &conversation_id,
        mode,
        attachment_file_ids.as_deref(),
        context_refs.as_deref(),
    )
    .await
}

// Menyimpan status pembatalan untuk stream AI yang sedang berjalan
pub struct StreamRegistry {
    active: Mutex<HashMap<String, StreamCancelToken>>,
}

impl Default for StreamRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl StreamRegistry {
    pub fn new() -> Self {
        Self {
            active: Mutex::new(HashMap::new()),
        }
    }

    fn register(&self, stream_id: &str) -> StreamCancelToken {
        let token = StreamCancelToken::new();
        if let Ok(mut map) = self.active.lock() {
            map.insert(stream_id.to_string(), token.clone());
        }
        token
    }

    pub fn cancel(&self, stream_id: &str) -> bool {
        if let Ok(map) = self.active.lock() {
            if let Some(token) = map.get(stream_id) {
                token.cancel();
                return true;
            }
        }
        false
    }

    fn remove(&self, stream_id: &str) {
        if let Ok(mut map) = self.active.lock() {
            map.remove(stream_id);
        }
    }

    #[cfg(test)]
    fn contains(&self, stream_id: &str) -> bool {
        self.active
            .lock()
            .map(|map| map.contains_key(stream_id))
            .unwrap_or(false)
    }
}

// Guard RAII untuk memastikan StreamRegistry selalu dibersihkan saat stream selesai, gagal, atau dibatalkan
struct StreamRegistrationGuard<'a> {
    registry: &'a StreamRegistry,
    stream_id: String,
}

impl<'a> StreamRegistrationGuard<'a> {
    fn register(registry: &'a StreamRegistry, stream_id: &str) -> (Self, StreamCancelToken) {
        let token = registry.register(stream_id);
        (
            Self {
                registry,
                stream_id: stream_id.to_string(),
            },
            token,
        )
    }
}

impl Drop for StreamRegistrationGuard<'_> {
    fn drop(&mut self) {
        self.registry.remove(&self.stream_id);
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    Chunk { delta: String },
    Status { status: String },
    Done { response: AIResponse },
    Error { message: String },
}

// Menjalankan streaming AI berbasis Provider -> Provider Variant -> Credential -> Shared Adapter -> Model
#[allow(dead_code)]
pub(crate) async fn execute_streaming_with_variants<F>(
    database: &Database,
    gateway: &AIGateway,
    credentials: &dyn CredentialStore,
    stream_registry: &StreamRegistry,
    stream_id: &str,
    conversation_id: &str,
    mode: AIResponseMode,
    emit_event: F,
) -> Result<AIResponse, String>
where
    F: FnMut(StreamEvent) + Send,
{
    execute_streaming_with_variants_and_files(
        database,
        None,
        gateway,
        credentials,
        stream_registry,
        stream_id,
        conversation_id,
        mode,
        None,
        None,
        emit_event,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn execute_streaming_with_variants_and_files<F>(
    database: &Database,
    app_data_dir: Option<&Path>,
    gateway: &AIGateway,
    credentials: &dyn CredentialStore,
    stream_registry: &StreamRegistry,
    stream_id: &str,
    conversation_id: &str,
    mode: AIResponseMode,
    attachment_file_ids: Option<&[String]>,
    context_refs: Option<&[ContextRef]>,
    mut emit_event: F,
) -> Result<AIResponse, String>
where
    F: FnMut(StreamEvent) + Send,
{
    let (_stream_guard, cancel_token) =
        StreamRegistrationGuard::register(stream_registry, stream_id);

    let initial_memory_updates = extract_memories_for_latest_user_turn(database, conversation_id);
    let mut messages = match build_request_messages(database, conversation_id) {
        Ok(msgs) => msgs,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };
    let (merged_attachment_ids, context_block) =
        prepare_context_refs_for_turn(database, attachment_file_ids, context_refs);
    if !context_block.is_empty() {
        if let Some(sys_msg) = messages.first_mut().filter(|m| m.role == "system") {
            sys_msg.content.push_str("\n\n");
            sys_msg.content.push_str(&context_block);
        }
    }

    let latest_user_prompt = messages
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .map(|m| m.content.clone())
        .unwrap_or_default();

    let recent_file_context_text: String = messages
        .iter()
        .filter(|m| m.role != "system")
        .rev()
        .take(6)
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    let (conv_files, active_files, routing_contexts) = resolve_turn_file_context(
        database,
        app_data_dir,
        conversation_id,
        merged_attachment_ids.as_deref(),
    );

    if let Some(file_prompt) =
        file_tools::build_file_workspace_system_prompt(&conv_files, &recent_file_context_text)
    {
        if let Some(sys_msg) = messages.first_mut().filter(|m| m.role == "system") {
            sys_msg.content.push_str("\n\n");
            sys_msg.content.push_str(&file_prompt);
        }
    }

    if let Some(sys_msg) = messages.first_mut().filter(|m| m.role == "system") {
        let web_prompt =
            web_tools::build_web_tools_system_prompt(web_tools::is_web_access_enabled(database));
        sys_msg.content.push_str("\n\n");
        sys_msg.content.push_str(&web_prompt);
        sys_msg.content.push_str("\n\n");
        sys_msg
            .content
            .push_str(&ai_memory::build_memory_tools_system_prompt());
        sys_msg.content.push_str("\n\n");
        sys_msg
            .content
            .push_str(crate::productivity::timers::build_timer_tools_system_prompt());
        sys_msg.content.push_str("\n\n");
        sys_msg
            .content
            .push_str(&crate::productivity::notes_tools::build_notes_tools_system_prompt());
        if mode == AIResponseMode::Quick {
            sys_msg.content.push_str(
                "\n\nQuick Mode: Answer directly, naturally, and concisely without unnecessary preamble.",
            );
        }
    }

    let variants = match provider_variant::list(database) {
        Ok(v) => v,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };

    ensure_auto_routing_models_cached(database, gateway, credentials, &variants).await;
    let registry = match gateway::build_centralized_registry_with_variants(
        gateway.http_client(),
        &variants,
        credentials,
    ) {
        Ok(reg) => reg,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };

    let config = match resolve_effective_routing_config(database, credentials) {
        Ok(cfg) => cfg,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };

    let adaptive = match adaptive_router::resolve_adaptive_route(
        &config,
        &AdaptiveRoutingInput {
            mode,
            user_prompt: &latest_user_prompt,
            attachments: &routing_contexts,
            require_streaming: true,
            require_tool_calling: !active_files.is_empty(),
        },
        &variants,
        |vid| credentials.has_variant(vid).unwrap_or(false),
        |v| load_cached_models_for_variant_entry(database, v, true),
    ) {
        Ok(dec) => dec,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };
    let resolved = adaptive.resolved;

    if registry
        .validate_capability(&resolved.primary_provider, ProviderCapability::Streaming)
        .is_err()
        || registry
            .validate_capability(&resolved.primary_provider, ProviderCapability::Cancellation)
            .is_err()
    {
        let msg = format!(
            "Unsupported capability: streaming is not supported by provider '{}'",
            provider_display_name(&resolved.primary_provider)
        );
        emit_event(StreamEvent::Error {
            message: msg.clone(),
        });
        return Err(msg);
    }

    let Some(primary_vid) = resolved.primary_variant_id.clone() else {
        let msg = "Primary variant ID is missing.".to_string();
        emit_event(StreamEvent::Error {
            message: msg.clone(),
        });
        return Err(msg);
    };

    let primary_bound = match registry.resolve_variant_provider(&primary_vid, credentials) {
        Ok(bound) => bound,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };

    let primary_attachments = prepare_multimodal_attachments(
        database,
        app_data_dir,
        &active_files,
        &adaptive.primary_capabilities,
    );
    let primary_model_for_tools = resolved.primary_api_model.clone();
    let primary_request = build_ai_request_with_attachments(
        messages.clone(),
        resolved.primary_api_model,
        primary_attachments,
    )
    .with_fast_mode(mode == AIResponseMode::Quick);

    let fallback_bound: Option<(VariantBoundProvider, AIRequest)> = match &resolved.fallback {
        Some((fb_provider_id, Some(fb_vid), fb_model)) => {
            if registry
                .validate_capability(fb_provider_id, ProviderCapability::Streaming)
                .is_ok()
            {
                let fb_caps = catalog::infer_model_capabilities(fb_provider_id, fb_model);
                let fb_atts =
                    prepare_multimodal_attachments(database, app_data_dir, &active_files, &fb_caps);
                registry
                    .resolve_variant_provider(fb_vid, credentials)
                    .ok()
                    .map(|p| {
                        (
                            p,
                            build_ai_request_with_attachments(
                                messages.clone(),
                                fb_model.clone(),
                                fb_atts,
                            )
                            .with_fast_mode(mode == AIResponseMode::Quick),
                        )
                    })
            } else {
                None
            }
        }
        _ => None,
    };

    let mut stream_filter = file_tools::ToolCallStreamFilter::new();
    let final_result = gateway::execute_stream_with_fallback(
        &primary_bound,
        fallback_bound
            .as_ref()
            .map(|(provider, request)| (provider as &dyn StreamProvider, request.clone())),
        primary_request,
        &cancel_token,
        |delta| {
            let safe_delta = stream_filter.push(delta);
            if !safe_delta.is_empty() {
                emit_event(StreamEvent::Chunk { delta: safe_delta });
            }
        },
    )
    .await;
    let remaining_safe = stream_filter.finish();
    if !remaining_safe.is_empty() {
        emit_event(StreamEvent::Chunk {
            delta: remaining_safe,
        });
    }

    match final_result {
        Ok(mut response) => {
            let mut routing_meta = adaptive.metadata;
            if let Some(meta) = &response.fallback {
                if meta.fallback_used {
                    if let Some((fb_prov, Some(fb_vid), fb_mod)) = &resolved.fallback {
                        record_variant_verification(database, fb_vid, true);
                        routing_meta.actual_provider = fb_prov.clone();
                        routing_meta.actual_variant_id = Some(fb_vid.clone());
                        routing_meta.actual_model = fb_mod.clone();
                        routing_meta.actual_model_display_name =
                            catalog::humanize_model_display_name(fb_prov, fb_mod);
                    }
                } else {
                    record_variant_verification(database, &primary_vid, true);
                }
            }
            response = execute_ai_file_tool_loop(
                database,
                app_data_dir,
                gateway,
                credentials,
                &primary_bound,
                &primary_model_for_tools,
                &resolved.primary_provider,
                conversation_id,
                &messages,
                response,
                initial_memory_updates,
                |status| {
                    emit_event(StreamEvent::Status {
                        status: status.to_string(),
                    });
                },
            )
            .await;
            response = response.with_routing(routing_meta);
            emit_event(StreamEvent::Done {
                response: response.clone(),
            });
            Ok(response)
        }
        Err(error) => {
            if error == AIError::Authentication {
                record_variant_verification(database, &primary_vid, false);
            }
            let msg = format_ai_error(&resolved.primary_provider, &error);
            emit_event(StreamEvent::Error {
                message: msg.clone(),
            });
            Err(msg)
        }
    }
}

// Menjalankan streaming AI lintas provider dengan jaminan tepat satu terminal event (Done ATAU Error)
// dan pembersihan otomatis StreamRegistry lewat RAII guard (dipertahankan untuk pengujian unit registry).
#[allow(dead_code)]
pub(crate) async fn execute_streaming_with_registry<F>(
    database: &Database,
    registry: &ProviderRegistry,
    stream_registry: &StreamRegistry,
    stream_id: &str,
    conversation_id: &str,
    mode: AIResponseMode,
    mut emit_event: F,
) -> Result<AIResponse, String>
where
    F: FnMut(StreamEvent) + Send,
{
    let (_stream_guard, cancel_token) =
        StreamRegistrationGuard::register(stream_registry, stream_id);

    extract_memories_for_latest_user_turn(database, conversation_id);
    let messages = match build_request_messages(database, conversation_id) {
        Ok(msgs) => msgs,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };

    let config = match load_effective_routing_config(database) {
        Ok(cfg) => cfg,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };

    let resolved = match config.resolve_for_mode(mode, |p| registry.is_available(p)) {
        Ok(r) => r,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };

    if registry
        .validate_capability(&resolved.primary_provider, ProviderCapability::Streaming)
        .is_err()
        || registry
            .validate_capability(&resolved.primary_provider, ProviderCapability::Cancellation)
            .is_err()
    {
        let msg = format!(
            "Unsupported capability: streaming is not supported by provider '{}'",
            provider_display_name(&resolved.primary_provider)
        );
        emit_event(StreamEvent::Error {
            message: msg.clone(),
        });
        return Err(msg);
    }

    let primary_stream = match registry.get_stream(&resolved.primary_provider) {
        Ok(provider) => provider,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };

    let primary_request = build_ai_request(messages.clone(), resolved.primary_api_model);

    let fallback_stream_pair: Option<(Arc<dyn StreamProvider>, AIRequest)> =
        match &resolved.fallback {
            Some((fb_provider_id, _, fb_model)) => registry
                .get_stream(fb_provider_id)
                .ok()
                .map(|p| (p, build_ai_request(messages, fb_model.clone()))),
            None => None,
        };

    let final_result = gateway::execute_stream_with_fallback(
        primary_stream.as_ref(),
        fallback_stream_pair
            .as_ref()
            .map(|(provider, request)| (provider.as_ref(), request.clone())),
        primary_request,
        &cancel_token,
        |delta| {
            emit_event(StreamEvent::Chunk {
                delta: delta.to_string(),
            });
        },
    )
    .await;

    match final_result {
        Ok(response) => {
            if let Some(meta) = &response.fallback {
                if meta.fallback_used {
                    if let Some((fb_id, _, _)) = &resolved.fallback {
                        record_provider_verification(database, fb_id, true);
                    }
                } else {
                    record_provider_verification(database, &resolved.primary_provider, true);
                }
            }
            emit_event(StreamEvent::Done {
                response: response.clone(),
            });
            Ok(response)
        }
        Err(error) => {
            if error == AIError::Authentication {
                record_provider_verification(database, &resolved.primary_provider, false);
            }
            let msg = format_ai_error(&resolved.primary_provider, &error);
            emit_event(StreamEvent::Error {
                message: msg.clone(),
            });
            Err(msg)
        }
    }
}

#[tauri::command]
pub fn get_web_search_config(
    app_state: State<'_, AppState>,
) -> Result<web_tools::WebSearchConfigStatus, String> {
    let store = EncryptedVaultStore::new(&app_state.app_data_dir);
    Ok(web_tools::get_web_search_config_status(
        &app_state.database,
        &store,
    ))
}

#[tauri::command]
pub fn save_web_search_config(
    provider: String,
    api_key: Option<String>,
    clear_key: Option<bool>,
    app_state: State<'_, AppState>,
) -> Result<web_tools::WebSearchConfigStatus, String> {
    let store = EncryptedVaultStore::new(&app_state.app_data_dir);
    web_tools::save_web_search_config(
        &app_state.database,
        &store,
        &provider,
        api_key.as_deref(),
        clear_key.unwrap_or(false),
    )
}

#[tauri::command]
pub fn search_context_mentions(
    query: String,
    kind_filter: Option<String>,
    app_state: State<'_, AppState>,
) -> Result<Vec<ContextMentionSuggestion>, String> {
    context_mentions::search_mentions(&app_state.database, &query, kind_filter.as_deref())
}

#[tauri::command]
pub fn preview_context_ref(
    context_ref: ContextRef,
    app_state: State<'_, AppState>,
) -> Result<String, String> {
    context_mentions::preview_context_ref(&app_state.database, &context_ref)
}

#[tauri::command]
pub async fn generate_ai_response_stream(
    stream_id: String,
    conversation_id: String,
    mode: AIResponseMode,
    attachment_file_ids: Option<Vec<String>>,
    context_refs: Option<Vec<ContextRef>>,
    on_event: Channel<StreamEvent>,
    app_state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
    stream_registry: State<'_, Arc<StreamRegistry>>,
) -> Result<AIResponse, String> {
    let store = EncryptedVaultStore::new(&app_state.app_data_dir);

    execute_streaming_with_variants_and_files(
        &app_state.database,
        Some(&app_state.app_data_dir),
        gateway.as_ref(),
        &store,
        stream_registry.as_ref(),
        &stream_id,
        &conversation_id,
        mode,
        attachment_file_ids.as_deref(),
        context_refs.as_deref(),
        |event| {
            let _ = on_event.send(event);
        },
    )
    .await
}

#[tauri::command]
pub fn cancel_ai_stream(
    stream_id: String,
    stream_registry: State<'_, Arc<StreamRegistry>>,
) -> bool {
    stream_registry.cancel(&stream_id)
}

#[tauri::command]
pub fn list_providers_metadata(
    app_state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
) -> Result<Vec<ProviderMetadata>, String> {
    let store = EncryptedVaultStore::new(&app_state.app_data_dir);
    let variants = provider_variant::list(&app_state.database)?;
    let registry = gateway::build_centralized_registry_with_variants(
        gateway.http_client(),
        &variants,
        &store,
    )?;
    Ok(registry.list_metadata())
}

#[tauri::command]
pub fn get_routing_config(app_state: State<'_, AppState>) -> Result<RoutingConfig, String> {
    let store = EncryptedVaultStore::new(&app_state.app_data_dir);
    resolve_effective_routing_config(&app_state.database, &store)
}

#[tauri::command]
pub fn save_routing_config(
    config: RoutingConfig,
    app_state: State<'_, AppState>,
) -> Result<RoutingConfig, String> {
    let store = EncryptedVaultStore::new(&app_state.app_data_dir);
    let variants = provider_variant::list(&app_state.database)?;
    let normalized = config.validate_with_variants(
        |vid| variants.iter().find(|v| v.id == vid).cloned(),
        |vid| store.has_variant(vid).unwrap_or(false),
    )?;
    let serialized = serde_json::to_string(&normalized)
        .map_err(|err| format!("Failed to serialize routing configuration: {err}"))?;
    settings::set(&app_state.database, ROUTING_SETTING_KEY, &serialized)?;
    Ok(normalized)
}

fn load_cached_dynamic_models(database: &Database, provider: &str) -> Vec<String> {
    settings::get(database, &models_cache_setting_key(provider))
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .unwrap_or_default()
}

fn load_cached_variant_models(database: &Database, variant_id: &str) -> Option<Vec<String>> {
    settings::get(database, &variant_models_cache_setting_key(variant_id))
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
}

fn save_cached_variant_models(database: &Database, variant_id: &str, models: &[String]) {
    if let Ok(serialized) = serde_json::to_string(models) {
        let _ = settings::set(
            database,
            &variant_models_cache_setting_key(variant_id),
            &serialized,
        );
    }
}

pub(crate) async fn list_models_for_variant_with_store(
    database: &Database,
    gateway: &AIGateway,
    credentials: &dyn CredentialStore,
    provider_id: &str,
    variant: &ProviderVariantRecord,
    refresh: bool,
) -> Result<Vec<ModelCatalogEntry>, String> {
    if variant.provider_id != provider_id {
        return Err(format!(
            "Variant '{}' belongs to {} and not {}.",
            variant.name,
            provider_display_name(&variant.provider_id),
            provider_display_name(provider_id)
        ));
    }

    let variants = vec![variant.clone()];
    let registry = gateway::build_centralized_registry_with_variants(
        gateway.http_client(),
        &variants,
        credentials,
    )?;
    registry.validate_capability(provider_id, ProviderCapability::DynamicModelListing)?;

    let available = registry.is_variant_available(&variant.id);

    let (dynamic_ids, has_refreshed) = if refresh {
        let api_key = credentials.get_variant(&variant.id)?.ok_or_else(|| {
            format!(
                "Variant '{}' ({}) has no API key configured. Add its API key first.",
                variant.name,
                provider_display_name(provider_id)
            )
        })?;

        let (_, adapter) = registry.get_variant_adapter(&variant.id)?;
        let fetched = adapter
            .list_models_with_api_key_and_base_url(&api_key, variant.base_url.as_deref())
            .await?;
        record_variant_verification(database, &variant.id, true);
        save_cached_variant_models(database, &variant.id, &fetched);
        (fetched, true)
    } else if let Some(cached) = load_cached_variant_models(database, &variant.id) {
        (cached, true)
    } else {
        (Vec::new(), false)
    };

    catalog::build_variant_catalog(
        provider_id,
        &variant.id,
        &dynamic_ids,
        has_refreshed,
        available,
    )
}

#[tauri::command]
pub async fn list_provider_models(
    provider: String,
    variant_id: Option<String>,
    refresh: bool,
    app_state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
) -> Result<Vec<ModelCatalogEntry>, String> {
    let provider_id = provider.trim();
    if !is_supported_provider(provider_id) {
        return Err(format!("Unsupported provider '{provider_id}'"));
    }

    let store = EncryptedVaultStore::new(&app_state.app_data_dir);

    if let Some(vid) = variant_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let variant = provider_variant::get(&app_state.database, vid)?
            .ok_or_else(|| format!("Provider variant '{}' was not found.", vid))?;
        return list_models_for_variant_with_store(
            &app_state.database,
            gateway.as_ref(),
            &store,
            provider_id,
            &variant,
            refresh,
        )
        .await;
    }

    // Bila `variant_id` tidak dikirim: cari varian aktif & terkonfigurasi milik provider jika ada
    let variants = provider_variant::list_by_provider(&app_state.database, provider_id)?;
    if let Some(first_configured) = variants
        .iter()
        .find(|v| v.enabled && store.has_variant(&v.id).unwrap_or(false))
        .or_else(|| variants.first())
    {
        return list_models_for_variant_with_store(
            &app_state.database,
            gateway.as_ref(),
            &store,
            provider_id,
            first_configured,
            refresh,
        )
        .await;
    }

    if refresh {
        return Err(format!(
            "No variant configured for {}. Add a variant and API key in Settings first.",
            provider_display_name(provider_id)
        ));
    }

    let cached = load_cached_dynamic_models(&app_state.database, provider_id);
    catalog::build_provider_catalog(provider_id, &cached, false)
}

#[tauri::command]
pub fn list_unified_model_catalog(
    app_state: State<'_, AppState>,
) -> Result<Vec<ModelCatalogEntry>, String> {
    let store = EncryptedVaultStore::new(&app_state.app_data_dir);
    let variants = provider_variant::list(&app_state.database)?;
    let mut dynamic_by_provider = BTreeMap::new();

    for provider in SUPPORTED_PROVIDERS {
        let mut combined = load_cached_dynamic_models(&app_state.database, provider);
        for v in variants.iter().filter(|v| v.provider_id == provider) {
            if let Some(cached) = load_cached_variant_models(&app_state.database, &v.id) {
                combined.extend(cached);
            }
        }
        dynamic_by_provider.insert(provider.to_string(), combined);
    }

    Ok(catalog::build_unified_catalog(
        |provider| {
            variants.iter().any(|v| {
                v.provider_id == provider && v.enabled && store.has_variant(&v.id).unwrap_or(false)
            })
        },
        &dynamic_by_provider,
    ))
}

// Mengambil daftar model TokenMurah untuk kompatibilitas halaman pengaturan
#[tauri::command]
pub async fn list_tokenmurah_models(
    variant_id: Option<String>,
    app_state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
) -> Result<Vec<String>, String> {
    let entries = list_provider_models(
        "tokenmurah".to_string(),
        variant_id,
        true,
        app_state,
        gateway,
    )
    .await?;
    Ok(entries.into_iter().map(|e| e.api_model_id).collect())
}

// Command khusus untuk menguji AI Chat tanpa API key
#[tauri::command]
pub async fn generate_mock_ai_response(
    message: String,
    mode: AIResponseMode,
) -> Result<AIResponse, String> {
    // Mock hanya boleh digunakan pada development build
    #[cfg(debug_assertions)]
    {
        let gateway = AIGateway::new();
        let provider = MockProvider::success();

        // Menentukan nama model berdasarkan mode yang dipilih
        let model = match mode {
            AIResponseMode::Quick => "mock-quick",
            AIResponseMode::Conversation => "mock-conversation",
            AIResponseMode::Deep => "mock-deep",
        };

        // Menyiapkan request untuk Mock Provider
        let request = AIRequest::new(
            vec![AIMessage {
                role: "user".to_string(),
                content: message,
            }],
            model,
        );

        // Memproses request melalui AI Gateway
        gateway
            .generate_with_provider(&provider, request)
            .await
            .map_err(|error| format!("Mock AI failed: {error:?}"))
    }

    // Menolak penggunaan Mock pada production build
    #[cfg(not(debug_assertions))]
    {
        let _ = (message, mode);
        Err("Mock AI hanya tersedia pada development build".to_string())
    }
}

// Helper one-shot AI completion untuk modul internal (seperti Flows / Quiz Arena) menggunakan routing & fallback aktif user
// atau provider/variant/model override eksplisit dari Settings.
pub(crate) async fn generate_oneshot_text_for_mode(
    app_data_dir: &std::path::Path,
    database: &Database,
    gateway: &AIGateway,
    mode: AIResponseMode,
    prompt_messages: Vec<AIMessage>,
    override_target: Option<(String, Option<String>, Option<String>)>,
) -> Result<String, String> {
    let credentials = EncryptedVaultStore::new(app_data_dir);
    let variants = provider_variant::list(database)?;
    let registry = gateway::build_centralized_registry_with_variants(
        gateway.http_client(),
        &variants,
        &credentials,
    )?;
    let config = resolve_effective_routing_config(database, &credentials)?;
    let route = config.get_route(mode).clone();

    let resolve_route_variant = |provider_id: &str, vid_opt: &Option<String>| -> Option<String> {
        if let Some(vid) = vid_opt.as_deref() {
            if registry.is_variant_available(vid) {
                return Some(vid.to_string());
            }
        }
        variants
            .iter()
            .find(|v| v.provider_id == provider_id && registry.is_variant_available(&v.id))
            .map(|v| v.id.clone())
    };

    // If caller specified an explicit provider/variant/model in Settings, try it first!
    if let Some((ov_provider, ov_variant_id, ov_model)) = override_target {
        let trimmed_prov = ov_provider.trim();
        if !trimmed_prov.is_empty() {
            if let Some(vid) = resolve_route_variant(trimmed_prov, &ov_variant_id) {
                let chosen_model = ov_model
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| route.model.clone());
                let bound = registry.resolve_variant_provider(&vid, &credentials)?;
                let api_model = catalog::resolve_and_validate_model(trimmed_prov, &chosen_model, true)
                    .map(|e| e.api_model_id)
                    .unwrap_or(chosen_model);
                let req = build_ai_request(prompt_messages, api_model);
                let resp = gateway
                    .generate_with_provider(&bound, req)
                    .await
                    .map_err(|e| format!("AI generation failed ({trimmed_prov}): {e:?}"))?;
                return Ok(resp.content);
            }
        }
    }

    let (primary_vid, primary_model, secondary_opt) =
        if let Some(pvid) = resolve_route_variant(&route.provider, &route.variant_id) {
            let fb = match (&route.fallback_provider, &route.fallback_model) {
                (Some(fb_p), Some(fb_m)) => {
                    resolve_route_variant(fb_p, &route.fallback_variant_id)
                        .map(|fb_vid| (fb_p.clone(), fb_vid, fb_m.clone()))
                }
                _ => None,
            };
            (pvid, route.model, fb)
        } else if let (Some(fb_p), Some(fb_m)) =
            (&route.fallback_provider, &route.fallback_model)
        {
            if let Some(fb_vid) = resolve_route_variant(fb_p, &route.fallback_variant_id) {
                (fb_vid, fb_m.clone(), None)
            } else {
                return Err("Tidak ada AI provider aktif yang terkonfigurasi. Silakan cek Settings → AI Providers.".to_string());
            }
        } else {
            return Err("Tidak ada AI provider aktif yang terkonfigurasi. Silakan cek Settings → AI Providers.".to_string());
        };

    let primary_provider_id = variants
        .iter()
        .find(|v| v.id == primary_vid)
        .map(|v| v.provider_id.clone())
        .unwrap_or_default();
    let primary_bound = registry.resolve_variant_provider(&primary_vid, &credentials)?;
    let primary_entry =
        catalog::resolve_and_validate_model(&primary_provider_id, &primary_model, true)?;

    let primary_request = build_ai_request(prompt_messages.clone(), primary_entry.api_model_id);
    let fallback_pair = secondary_opt.and_then(|(fb_pid, fb_vid, fb_model)| {
        let fb_entry = catalog::resolve_and_validate_model(&fb_pid, &fb_model, true).ok()?;
        let fb_bound = registry
            .resolve_variant_provider(&fb_vid, &credentials)
            .ok()?;
        Some((
            fb_bound,
            build_ai_request(prompt_messages, fb_entry.api_model_id),
        ))
    });

    let resp = gateway
        .generate_with_fallback(
            &primary_bound,
            fallback_pair
                .as_ref()
                .map(|(p, req)| (p as &dyn crate::ai::providers::AIProvider, req.clone())),
            primary_request,
        )
        .await
        .map_err(|e| format!("AI generation failed: {e:?}"))?;

    Ok(resp.content)
}

// Menghasilkan ringkasan judul percakapan lewat mode Quick berbasis Provider Variant (fallback lokal jika gagal/offline)
pub(crate) async fn summarize_title_with_variants(
    database: &Database,
    gateway: &AIGateway,
    credentials: &dyn CredentialStore,
    first_user_message: &str,
    assistant_preview: Option<&str>,
) -> String {
    let fallback = ai_title::fallback_summary_title(first_user_message);

    let Ok(variants) = provider_variant::list(database) else {
        return fallback;
    };
    let Ok(registry) = gateway::build_centralized_registry_with_variants(
        gateway.http_client(),
        &variants,
        credentials,
    ) else {
        return fallback;
    };

    let config = match resolve_effective_routing_config(database, credentials) {
        Ok(cfg) => cfg,
        Err(_) => return fallback,
    };

    let quick_route = config.get_route(AIResponseMode::Quick).clone();
    let prompt_messages = ai_title::build_title_prompt(first_user_message, assistant_preview);

    let resolve_route_variant = |provider_id: &str, vid_opt: &Option<String>| -> Option<String> {
        if let Some(vid) = vid_opt.as_deref() {
            if registry.is_variant_available(vid) {
                return Some(vid.to_string());
            }
        }
        variants
            .iter()
            .find(|v| v.provider_id == provider_id && registry.is_variant_available(&v.id))
            .map(|v| v.id.clone())
    };

    let (primary_vid, primary_model, secondary_opt) =
        if let Some(pvid) = resolve_route_variant(&quick_route.provider, &quick_route.variant_id) {
            let fb = match (&quick_route.fallback_provider, &quick_route.fallback_model) {
                (Some(fb_p), Some(fb_m)) => {
                    resolve_route_variant(fb_p, &quick_route.fallback_variant_id)
                        .map(|fb_vid| (fb_p.clone(), fb_vid, fb_m.clone()))
                }
                _ => None,
            };
            (pvid, quick_route.model, fb)
        } else if let (Some(fb_p), Some(fb_m)) =
            (&quick_route.fallback_provider, &quick_route.fallback_model)
        {
            if let Some(fb_vid) = resolve_route_variant(fb_p, &quick_route.fallback_variant_id) {
                (fb_vid, fb_m.clone(), None)
            } else {
                return fallback;
            }
        } else {
            return fallback;
        };

    let Ok(primary_bound) = registry.resolve_variant_provider(&primary_vid, credentials) else {
        return fallback;
    };
    let Ok(primary_entry) = catalog::resolve_and_validate_model(
        &variants
            .iter()
            .find(|v| v.id == primary_vid)
            .map(|v| v.provider_id.clone())
            .unwrap_or_default(),
        &primary_model,
        true,
    ) else {
        return fallback;
    };

    let primary_request = build_ai_request(prompt_messages.clone(), primary_entry.api_model_id);
    let fallback_pair = secondary_opt.and_then(|(fb_pid, fb_vid, fb_model)| {
        let fb_entry = catalog::resolve_and_validate_model(&fb_pid, &fb_model, true).ok()?;
        let fb_bound = registry
            .resolve_variant_provider(&fb_vid, credentials)
            .ok()?;
        Some((
            fb_bound,
            build_ai_request(prompt_messages, fb_entry.api_model_id),
        ))
    });

    match gateway
        .generate_with_fallback(
            &primary_bound,
            fallback_pair
                .as_ref()
                .map(|(p, req)| (p as &dyn crate::ai::providers::AIProvider, req.clone())),
            primary_request,
        )
        .await
    {
        Ok(response) => ai_title::sanitize_generated_title(&response.content).unwrap_or(fallback),
        Err(_) => fallback,
    }
}

// Menghasilkan ringkasan judul percakapan lewat mode Quick lintas provider terdaftar (dipertahankan untuk pengujian registry langsung)
#[allow(dead_code)]
pub(crate) async fn summarize_title_with_registry(
    database: &Database,
    gateway: &AIGateway,
    registry: &ProviderRegistry,
    first_user_message: &str,
    assistant_preview: Option<&str>,
) -> String {
    let fallback = ai_title::fallback_summary_title(first_user_message);

    let config = match load_effective_routing_config(database) {
        Ok(cfg) => cfg,
        Err(_) => return fallback,
    };

    let quick_route = config.get_route(AIResponseMode::Quick).clone();
    let prompt_messages = ai_title::build_title_prompt(first_user_message, assistant_preview);

    // Pilih primary Quick jika tersedia; jika primary Quick belum dikonfigurasi tapi fallback Quick tersedia, gunakan fallback Quick.
    let (primary_id, primary_model, secondary_opt) = if registry.is_available(&quick_route.provider)
    {
        let fb = match (&quick_route.fallback_provider, &quick_route.fallback_model) {
            (Some(fb_p), Some(fb_m)) if registry.is_available(fb_p) => {
                Some((fb_p.clone(), fb_m.clone()))
            }
            _ => None,
        };
        (quick_route.provider, quick_route.model, fb)
    } else if let (Some(fb_p), Some(fb_m)) =
        (&quick_route.fallback_provider, &quick_route.fallback_model)
    {
        if registry.is_available(fb_p) {
            (fb_p.clone(), fb_m.clone(), None)
        } else {
            return fallback;
        }
    } else {
        return fallback;
    };

    let Ok(primary_entry) = catalog::resolve_and_validate_model(&primary_id, &primary_model, true)
    else {
        return fallback;
    };
    let Ok(primary_provider) = registry.get(&primary_id) else {
        return fallback;
    };

    let primary_request = build_ai_request(prompt_messages.clone(), primary_entry.api_model_id);
    let fallback_pair = secondary_opt.and_then(|(fb_id, fb_model)| {
        let fb_entry = catalog::resolve_and_validate_model(&fb_id, &fb_model, true).ok()?;
        let fb_prov = registry.get(&fb_id).ok()?;
        Some((
            fb_prov,
            build_ai_request(prompt_messages, fb_entry.api_model_id),
        ))
    });

    match gateway
        .generate_with_fallback(
            primary_provider.as_ref(),
            fallback_pair
                .as_ref()
                .map(|(p, req)| (p.as_ref(), req.clone())),
            primary_request,
        )
        .await
    {
        Ok(response) => ai_title::sanitize_generated_title(&response.content).unwrap_or(fallback),
        Err(_) => fallback,
    }
}

async fn summarize_title_with_ai_or_fallback(
    app_data_dir: &std::path::Path,
    database: &Database,
    gateway: &AIGateway,
    first_user_message: &str,
    assistant_preview: Option<&str>,
) -> String {
    let store = EncryptedVaultStore::new(app_data_dir);
    summarize_title_with_variants(
        database,
        gateway,
        &store,
        first_user_message,
        assistant_preview,
    )
    .await
}

#[tauri::command]
pub async fn generate_conversation_title(
    conversation_id: String,
    app_state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
) -> Result<String, String> {
    let messages = message::list(&app_state.database, conversation_id.clone())?;
    let first_user = messages
        .iter()
        .find(|m| m.role == "user")
        .map(|m| m.content.clone())
        .ok_or_else(|| "Conversation has no user messages".to_string())?;

    let assistant_preview = messages
        .iter()
        .find(|m| m.role == "assistant")
        .map(|m| m.content.clone());

    let new_title = summarize_title_with_ai_or_fallback(
        &app_state.app_data_dir,
        &app_state.database,
        gateway.as_ref(),
        &first_user,
        assistant_preview.as_deref(),
    )
    .await;

    conversation_repo::update_title_preserving_timestamp(
        &app_state.database,
        &conversation_id,
        new_title.clone(),
    )?;

    Ok(new_title)
}

#[tauri::command]
pub async fn summarize_existing_conversation_titles(
    app_state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
) -> Result<usize, String> {
    let mut all_conversations = conversation_repo::list(&app_state.database)?;
    let archived = conversation_repo::list_archived(&app_state.database)?;
    all_conversations.extend(archived);

    let mut updated_count = 0usize;

    for conv in all_conversations {
        if updated_count >= 20 {
            break;
        }

        let Ok(messages) = message::list(&app_state.database, conv.id.clone()) else {
            continue;
        };

        let Some(first_user) = messages.iter().find(|m| m.role == "user") else {
            continue;
        };

        if !ai_title::should_summarize_existing_title(&conv.title, &first_user.content) {
            continue;
        }

        let assistant_preview = messages
            .iter()
            .find(|m| m.role == "assistant")
            .map(|m| m.content.as_str());

        let summarized = summarize_title_with_ai_or_fallback(
            &app_state.app_data_dir,
            &app_state.database,
            gateway.as_ref(),
            &first_user.content,
            assistant_preview,
        )
        .await;

        if summarized != conv.title
            && conversation_repo::update_title_preserving_timestamp(
                &app_state.database,
                &conv.id,
                summarized,
            )
            .is_ok()
        {
            updated_count += 1;
        }
    }

    Ok(updated_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::conversation;
    use std::path::PathBuf;
    use uuid::Uuid;

    fn temp_db() -> (Database, PathBuf) {
        let path = std::env::temp_dir().join(format!("aera_ai_hist_{}.db", Uuid::new_v4()));
        let db = Database::new(&path).expect("failed to init test db");
        (db, path)
    }

    #[test]
    fn loads_chronological_history_isolated_per_conversation() {
        let (db, path) = temp_db();
        let conv_a = conversation::create(&db, "Conv A".to_string()).unwrap();
        let conv_b = conversation::create(&db, "Conv B".to_string()).unwrap();

        message::create(
            &db,
            conv_a.id.clone(),
            "user".to_string(),
            "First".to_string(),
            None,
            None,
        )
        .unwrap();
        message::create(
            &db,
            conv_a.id.clone(),
            "assistant".to_string(),
            "Reply 1".to_string(),
            None,
            None,
        )
        .unwrap();
        message::create(
            &db,
            conv_a.id.clone(),
            "user".to_string(),
            "Second".to_string(),
            None,
            None,
        )
        .unwrap();

        message::create(
            &db,
            conv_b.id.clone(),
            "user".to_string(),
            "Other chat".to_string(),
            None,
            None,
        )
        .unwrap();

        let hist_a = load_conversation_history(&db, &conv_a.id).unwrap();
        assert_eq!(hist_a.len(), 3);
        assert_eq!(hist_a[0].role, "user");
        assert_eq!(hist_a[0].content, "First");
        assert_eq!(hist_a[1].role, "assistant");
        assert_eq!(hist_a[1].content, "Reply 1");
        assert_eq!(hist_a[2].role, "user");
        assert_eq!(hist_a[2].content, "Second");

        let hist_b = load_conversation_history(&db, &conv_b.id).unwrap();
        assert_eq!(hist_b.len(), 1);
        assert_eq!(hist_b[0].content, "Other chat");

        assert!(load_conversation_history(&db, "").is_err());
        assert!(load_conversation_history(&db, "nonexistent-id").is_err());

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn builds_request_with_single_system_identity_and_chronological_history() {
        let (db, path) = temp_db();
        let conv = conversation::create(&db, "Identity Test".to_string()).unwrap();

        message::create(
            &db,
            conv.id.clone(),
            "user".to_string(),
            "Hi Aera".to_string(),
            None,
            None,
        )
        .unwrap();
        message::create(
            &db,
            conv.id.clone(),
            "assistant".to_string(),
            "Hello! How can I help?".to_string(),
            None,
            None,
        )
        .unwrap();
        message::create(
            &db,
            conv.id.clone(),
            "user".to_string(),
            "Who are you?".to_string(),
            None,
            None,
        )
        .unwrap();

        // Both non-streaming and streaming commands call build_request_messages + build_ai_request
        let messages = build_request_messages(&db, &conv.id).unwrap();
        let non_stream_req = build_ai_request(messages.clone(), "model-a".to_string());
        let stream_req = build_ai_request(messages, "model-b".to_string());

        for req in [&non_stream_req, &stream_req] {
            assert_eq!(req.messages.len(), 4);
            assert_eq!(req.messages[0].role, "system");
            assert!(
                req.messages[0]
                    .content
                    .contains(identity::AERA_SYSTEM_PROMPT)
            );
            assert!(req.messages[0].content.contains("User Preferences"));
            assert_eq!(
                req.messages.iter().filter(|m| m.role == "system").count(),
                1
            );
            assert_eq!(req.messages[1].role, "user");
            assert_eq!(req.messages[1].content, "Hi Aera");
            assert_eq!(req.messages[2].role, "assistant");
            assert_eq!(req.messages[2].content, "Hello! How can I help?");
            assert_eq!(req.messages[3].role, "user");
            assert_eq!(req.messages[3].content, "Who are you?");
        }

        // Verify system prompt was not persisted into SQLite
        let stored = message::list(&db, conv.id).unwrap();
        assert_eq!(stored.len(), 3);
        assert!(stored.iter().all(|m| m.role != "system"));

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    // Memastikan hanya memori relevan yang masuk ke context AI dan tetap terpisah dari history
    #[test]
    fn builds_request_with_relevant_memory_isolated_from_unrelated_memories() {
        let (db, path) = temp_db();
        let conv = conversation::create(&db, "Rust Help".to_string()).unwrap();

        crate::database::repositories::memory::create(
            &db,
            crate::database::repositories::memory::CreateMemoryInput {
                content: "User is building Aera in Rust".to_string(),
                category: crate::database::repositories::memory::MemoryCategory::Projects,
                importance: 4,
                confidence: 0.9,
                source_conversation_id: None,
                sources: vec![],
            },
        )
        .unwrap();

        crate::database::repositories::memory::create(
            &db,
            crate::database::repositories::memory::CreateMemoryInput {
                content: "User likes espresso in the morning".to_string(),
                category: crate::database::repositories::memory::MemoryCategory::Personal,
                importance: 3,
                confidence: 0.9,
                source_conversation_id: None,
                sources: vec![],
            },
        )
        .unwrap();

        message::create(
            &db,
            conv.id.clone(),
            "user".to_string(),
            "Help me debug Rust async code".to_string(),
            None,
            None,
        )
        .unwrap();

        // Default mode (always_recall = true): semua memori aktif ikut terbawa dengan memori relevan di urutan atas
        let always_on_messages = build_request_messages(&db, &conv.id).unwrap();
        assert_eq!(always_on_messages.len(), 2);
        assert_eq!(always_on_messages[0].role, "system");
        assert!(
            always_on_messages[0]
                .content
                .contains("Retrieved Personal Memories:")
        );
        let rust_pos = always_on_messages[0]
            .content
            .find("User is building Aera in Rust")
            .expect("relevant memory included");
        let espresso_pos = always_on_messages[0]
            .content
            .find("User likes espresso in the morning")
            .expect("core memory also recalled when always_recall is enabled");
        assert!(rust_pos < espresso_pos);

        // Saat always_recall dinonaktifkan, hanya memori yang relevan secara kata kunci yang disertakan
        crate::database::repositories::settings::set(
            &db,
            ai_memory::ALWAYS_RECALL_MEMORY_SETTING_KEY,
            "false",
        )
        .unwrap();
        let messages = build_request_messages(&db, &conv.id).unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].role, "system");
        assert!(messages[0].content.contains("Retrieved Personal Memories:"));
        assert!(
            messages[0]
                .content
                .contains("User is building Aera in Rust")
        );
        assert!(!messages[0].content.contains("espresso"));
        assert_eq!(messages[1].role, "user");

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    // Memastikan percakapan baru dapat mengambil nama user dari memori percakapan sebelumnya secara konsisten di jalur streaming & non-streaming
    #[test]
    fn new_conversation_retrieves_user_name_consistently_for_stream_and_non_stream() {
        let (db, path) = temp_db();
        let old_conv = conversation::create(&db, "Old Chat".to_string()).unwrap();
        let old_msg = message::create(
            &db,
            old_conv.id.clone(),
            "user".to_string(),
            "Nama saya Rasta.".to_string(),
            None,
            None,
        )
        .unwrap();
        ai_memory::extract_and_store_from_user_message(
            &db,
            &old_conv.id,
            &old_msg.id,
            "Nama saya Rasta.",
        )
        .unwrap();

        let new_conv = conversation::create(&db, "New Chat".to_string()).unwrap();
        message::create(
            &db,
            new_conv.id.clone(),
            "user".to_string(),
            "Aku siapa?".to_string(),
            None,
            None,
        )
        .unwrap();

        let messages = build_request_messages(&db, &new_conv.id).unwrap();
        let non_stream_req = build_ai_request(messages.clone(), "model-a".to_string());
        let stream_req = build_ai_request(messages, "model-a".to_string());

        assert_eq!(non_stream_req.messages.len(), stream_req.messages.len());
        assert_eq!(
            non_stream_req.messages[0].content,
            stream_req.messages[0].content
        );
        assert_eq!(
            stream_req
                .messages
                .iter()
                .filter(|m| m.role == "system")
                .count(),
            1
        );
        assert!(
            stream_req.messages[0]
                .content
                .contains("User's name is Rasta")
        );
        assert!(
            !stream_req.messages[0]
                .content
                .contains("Always mention user's name")
        );

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    // Memastikan StreamRegistry selalu dibersihkan setelah sukses, error, dan cancellation
    #[test]
    fn stream_registry_cleans_up_after_success_error_and_cancellation() {
        let registry = StreamRegistry::new();

        // Skenario sukses: guard keluar dari scope
        {
            let (_guard, token) = StreamRegistrationGuard::register(&registry, "stream-ok");
            assert!(registry.contains("stream-ok"));
            assert!(!token.is_cancelled());
        }
        assert!(!registry.contains("stream-ok"));

        // Skenario error: guard keluar dari scope saat fungsi mengembalikan Err
        let err_outcome: Result<(), &str> = (|| {
            let (_guard, _token) = StreamRegistrationGuard::register(&registry, "stream-err");
            assert!(registry.contains("stream-err"));
            Err("simulated error")
        })();
        assert!(err_outcome.is_err());
        assert!(!registry.contains("stream-err"));

        // Skenario cancellation: cancel() menandai token, lalu guard membersihkan registry
        {
            let (_guard, token) = StreamRegistrationGuard::register(&registry, "stream-cancel");
            assert!(registry.contains("stream-cancel"));
            assert!(registry.cancel("stream-cancel"));
            assert!(token.is_cancelled());
        }
        assert!(!registry.contains("stream-cancel"));
        assert!(!registry.cancel("stream-cancel"));
    }
}

#[cfg(test)]
mod multi_provider_integration_tests {
    use super::*;
    use crate::ai::preferences::{
        CommunicationStyle, LearningLevel, PreferredLanguage, ResponseDetail, UserPreferences,
    };
    use crate::ai::providers::adapters::{
        ProviderConfig, gemini::GeminiProvider, openai::OpenAIProvider,
        tokenmurah::TokenMurahProvider,
    };
    use crate::ai::providers::{
        PROVIDER_GEMINI, PROVIDER_OPENAI, PROVIDER_TOKENMURAH, ProviderCapabilities,
    };
    use crate::ai::routing::ModelRoute;
    use crate::database::repositories::conversation;
    use crate::security::{InMemoryCredentialStore, list_credential_statuses};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use uuid::Uuid;

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap()
    }

    fn temp_db() -> (Database, PathBuf) {
        let path = std::env::temp_dir().join(format!("aera_mp_int_{}.db", Uuid::new_v4()));
        let db = Database::new(&path).expect("failed to init test db");
        (db, path)
    }

    struct CapturedHttp {
        request_line: String,
        headers_lower: String,
        body: String,
    }

    async fn read_http_request(stream: &mut tokio::net::TcpStream) -> CapturedHttp {
        let mut buf = Vec::with_capacity(4096);
        let mut temp = [0u8; 2048];
        let mut header_end = None;
        let mut content_length = 0usize;

        loop {
            let n = stream.read(&mut temp).await.unwrap_or(0);
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&temp[..n]);

            if header_end.is_none() {
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let end = pos + 4;
                    header_end = Some(end);
                    let header_str = String::from_utf8_lossy(&buf[..end]);
                    for line in header_str.lines() {
                        let lower = line.to_ascii_lowercase();
                        if let Some(rest) = lower.strip_prefix("content-length:") {
                            content_length = rest.trim().parse().unwrap_or(0);
                        }
                    }
                }
            }

            if let Some(end) = header_end {
                if buf.len() >= end + content_length {
                    break;
                }
            }
        }

        let end = header_end.unwrap_or(buf.len());
        let header_raw = String::from_utf8_lossy(&buf[..end]).to_string();
        let request_line = header_raw.lines().next().unwrap_or("").to_string();
        let body = String::from_utf8_lossy(&buf[end..]).to_string();

        CapturedHttp {
            request_line,
            headers_lower: header_raw.to_ascii_lowercase(),
            body,
        }
    }

    async fn spawn_single_mock(
        status: u16,
        content_type: &'static str,
        response_body: String,
    ) -> (
        String,
        Arc<AtomicUsize>,
        tokio::task::JoinHandle<CapturedHttp>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = hits.clone();

        let handle = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            hits_clone.fetch_add(1, Ordering::SeqCst);
            let captured = read_http_request(&mut socket).await;
            let raw_resp = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response_body.len(),
                response_body
            );
            let _ = socket.write_all(raw_resp.as_bytes()).await;
            let _ = socket.shutdown().await;
            captured
        });

        (format!("http://{addr}"), hits, handle)
    }

    fn save_routing(db: &Database, config: &RoutingConfig) {
        let json = serde_json::to_string(config).unwrap();
        settings::set(db, ROUTING_SETTING_KEY, &json).unwrap();
    }

    // Skenario 1, 2, 3, 8, 14: Generasi penuh TokenMurah, OpenAI Direct, dan Gemini Direct pada percakapan baru
    #[test]
    fn scenario_01_02_03_08_14_all_three_providers_generate_and_stream_independently() {
        runtime().block_on(async {
            let (db, db_path) = temp_db();
            let gateway = AIGateway::new();
            let stream_reg = StreamRegistry::new();

            let conv = conversation::create(&db, "New conversation".to_string()).unwrap();
            message::create(
                &db,
                conv.id.clone(),
                "user".to_string(),
                "Hello from integration suite".to_string(),
                None,
                None,
            )
            .unwrap();

            // 1. TokenMurah non-streaming
            let (tm_url, tm_hits, tm_req_handle) = spawn_single_mock(
                200,
                "application/json",
                r#"{"model":"gpt-4o-mini","choices":[{"message":{"content":"TokenMurah reply"}}]}"#
                    .to_string(),
            )
            .await;

            // 2. OpenAI Direct SSE streaming (Quick mode: gpt-6-luna)
            let (oa_url, oa_hits, oa_req_handle) = spawn_single_mock(
                200,
                "text/event-stream",
                concat!(
                    "data: {\"model\":\"gpt-6-luna\",\"choices\":[{\"delta\":{\"content\":\"OpenAI \"}}]}\n\n",
                    "data: {\"model\":\"gpt-6-luna\",\"choices\":[{\"delta\":{\"content\":\"Luna stream\"}}]}\n\n",
                    "data: [DONE]\n\n"
                )
                .to_string(),
            )
            .await;

            // 3. Gemini Direct SSE streaming (Conversation mode: gemini-3.8-flash, menyaring thought part)
            let (gm_url, gm_hits, gm_req_handle) = spawn_single_mock(
                200,
                "text/event-stream",
                concat!(
                    "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"internal reasoning\",\"thought\":true},{\"text\":\"Gemini \"}]}}]}\n\n",
                    "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Flash stream\"}]}}]}\n\n"
                )
                .to_string(),
            )
            .await;

            let mut registry = ProviderRegistry::new();
            registry
                .register_streaming(
                    PROVIDER_TOKENMURAH,
                    "TokenMurah",
                    ProviderCapabilities::full(),
                    Arc::new(TokenMurahProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{tm_url}/v1"), "tm-secret-key"),
                    )),
                )
                .unwrap();
            registry
                .register_streaming(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{oa_url}/v1"), "sk-openai-secret"),
                    )),
                )
                .unwrap();
            registry
                .register_streaming(
                    PROVIDER_GEMINI,
                    "Google Gemini",
                    GeminiProvider::capabilities(),
                    Arc::new(GeminiProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{gm_url}/v1beta"), "AIzaGeminiSecret"),
                    )),
                )
                .unwrap();

            let routing = RoutingConfig {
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
                    fallback_provider: Some(PROVIDER_OPENAI.to_string()),
                    fallback_variant_id: None,
                    fallback_model: Some("gpt-6-luna".to_string()),
                    attachment_mode: Default::default(),
                    attachment_provider: None,
                    attachment_variant_id: None,
                    attachment_model: None,
                },
                deep: ModelRoute {
                    provider: PROVIDER_TOKENMURAH.to_string(),
                    variant_id: None,
                    model: "gpt-4o-mini".to_string(),
                    fallback_provider: None,
                    fallback_variant_id: None,
                    fallback_model: None,
                    attachment_mode: Default::default(),
                    attachment_provider: None,
                    attachment_variant_id: None,
                    attachment_model: None,
                },
            };
            save_routing(&db, &routing);

            // Jalankan Deep -> TokenMurah non-streaming
            let tm_resp = execute_non_streaming_with_registry(
                &db,
                &gateway,
                &registry,
                &conv.id,
                AIResponseMode::Deep,
            )
            .await
            .unwrap();
            assert_eq!(tm_resp.content, "TokenMurah reply");
            assert_eq!(tm_resp.provider, "TokenMurah");
            assert_eq!(tm_hits.load(Ordering::SeqCst), 1);

            // Jalankan Quick -> OpenAI Direct streaming (primary sukses, Gemini fallback tidak dipanggil)
            let mut oa_events = Vec::new();
            let oa_resp = execute_streaming_with_registry(
                &db,
                &registry,
                &stream_reg,
                "stream-oa-1",
                &conv.id,
                AIResponseMode::Quick,
                |ev| oa_events.push(ev),
            )
            .await
            .unwrap();
            assert_eq!(oa_resp.content, "OpenAI Luna stream");
            assert_eq!(oa_resp.model, "gpt-6-luna");
            assert_eq!(oa_resp.provider, "OpenAI Direct");
            assert!(!oa_resp.fallback.as_ref().unwrap().fallback_used);
            assert_eq!(oa_hits.load(Ordering::SeqCst), 1);
            assert_eq!(gm_hits.load(Ordering::SeqCst), 0); // Fallback tidak tersentuh saat primary sukses!
            assert_eq!(
                oa_events
                    .iter()
                    .filter(|e| matches!(e, StreamEvent::Done { .. } | StreamEvent::Error { .. }))
                    .count(),
                1
            );

            // Jalankan Conversation -> Gemini Direct streaming
            let mut gm_events = Vec::new();
            let gm_resp = execute_streaming_with_registry(
                &db,
                &registry,
                &stream_reg,
                "stream-gm-1",
                &conv.id,
                AIResponseMode::Conversation,
                |ev| gm_events.push(ev),
            )
            .await
            .unwrap();
            assert_eq!(gm_resp.content, "Gemini Flash stream");
            assert_eq!(gm_resp.model, "gemini-3.8-flash");
            assert_eq!(gm_resp.provider, "Google Gemini");
            assert_eq!(gm_hits.load(Ordering::SeqCst), 1);

            let tm_captured = tm_req_handle.await.unwrap();
            let oa_captured = oa_req_handle.await.unwrap();
            let gm_captured = gm_req_handle.await.unwrap();

            assert!(tm_captured.headers_lower.contains("authorization: bearer tm-secret-key"));
            assert!(oa_captured.headers_lower.contains("authorization: bearer sk-openai-secret"));
            assert!(!oa_captured.body.contains("\"max_tokens\""));
            assert!(gm_captured.headers_lower.contains("x-goog-api-key: aizageminisecret"));
            assert!(gm_captured.request_line.contains("/v1beta/models/gemini-3.8-flash:streamGenerateContent?alt=sse"));
            assert!(gm_captured.body.contains("\"systemInstruction\""));

            // Pastikan system prompt tidak pernah disimpan ke tabel messages SQLite
            let persisted = message::list(&db, conv.id).unwrap();
            assert_eq!(persisted.len(), 1);
            assert_eq!(persisted[0].role, "user");

            drop(db);
            let _ = std::fs::remove_file(db_path);
        });
    }

    // Skenario 4, 5, 6, 7, 19: Missing credentials, invalid 401 credentials, provider unavailable, unknown model, & redaction
    #[test]
    fn scenario_04_05_06_07_19_credentials_unavailable_unknown_model_and_error_redaction() {
        runtime().block_on(async {
            let (db, db_path) = temp_db();
            let gateway = AIGateway::new();
            let conv = conversation::create(&db, "Security Test".to_string()).unwrap();
            message::create(
                &db,
                conv.id.clone(),
                "user".to_string(),
                "Test errors".to_string(),
                None,
                None,
            )
            .unwrap();

            // 4 & 6. Missing credentials / Provider unavailable
            let empty_store = InMemoryCredentialStore::new();
            let unconfigured_reg =
                gateway::build_centralized_registry(gateway.http_client(), &empty_store).unwrap();
            let missing_err = execute_non_streaming_with_registry(
                &db,
                &gateway,
                &unconfigured_reg,
                &conv.id,
                AIResponseMode::Quick,
            )
            .await
            .unwrap_err();
            assert!(missing_err.contains("OpenAI Direct"));
            assert!(missing_err.contains("not configured"));

            // 5 & 19. Invalid credentials (401) -> tidak memicu fallback & tidak pernah membocorkan API key
            let secret_key = "sk-SUPER-SECRET-DO-NOT-LEAK-999";
            let (oa_401_url, oa_401_hits, oa_401_handle) = spawn_single_mock(
                401,
                "application/json",
                format!(r#"{{"error":{{"message":"Incorrect API key provided: {secret_key}"}}}}"#),
            )
            .await;

            let mut reg_401 = ProviderRegistry::new();
            reg_401
                .register_streaming(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{oa_401_url}/v1"), secret_key),
                    )),
                )
                .unwrap();
            reg_401
                .register_streaming(
                    PROVIDER_GEMINI,
                    "Google Gemini",
                    GeminiProvider::capabilities(),
                    Arc::new(GeminiProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new("http://127.0.0.1:9/v1beta", "AIzaUnusedFallback"),
                    )),
                )
                .unwrap();

            save_routing(&db, &RoutingConfig::recommended_defaults());
            let auth_err = execute_non_streaming_with_registry(
                &db,
                &gateway,
                &reg_401,
                &conv.id,
                AIResponseMode::Quick,
            )
            .await
            .unwrap_err();
            let _ = oa_401_handle.await;

            assert_eq!(oa_401_hits.load(Ordering::SeqCst), 1);
            assert!(auth_err.contains("Authentication failed"));
            assert!(!auth_err.contains(secret_key));
            assert_eq!(
                settings::get(&db, "security.verified.openai")
                    .unwrap()
                    .as_deref(),
                Some("false")
            );

            // 7. Unknown / custom model ID diteruskan apa adanya tanpa silent substitution, dan HTTP 404 ditangani tanpa fallback
            let custom_entry =
                catalog::resolve_and_validate_model(PROVIDER_OPENAI, "gpt-custom-2026-x", true)
                    .unwrap();
            assert!(!custom_entry.verified);
            assert_eq!(custom_entry.api_model_id, "gpt-custom-2026-x");

            let (oa_404_url, _, oa_404_handle) = spawn_single_mock(
                404,
                "application/json",
                r#"{"error":{"message":"The model `gpt-custom-2026-x` does not exist"}}"#
                    .to_string(),
            )
            .await;
            let mut reg_404 = ProviderRegistry::new();
            reg_404
                .register_streaming(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{oa_404_url}/v1"), secret_key),
                    )),
                )
                .unwrap();
            let mut custom_routing = RoutingConfig::recommended_defaults();
            custom_routing.quick.model = "gpt-custom-2026-x".to_string();
            custom_routing.quick.fallback_provider = None;
            custom_routing.quick.fallback_model = None;
            save_routing(&db, &custom_routing);

            let err_404 = execute_non_streaming_with_registry(
                &db,
                &gateway,
                &reg_404,
                &conv.id,
                AIResponseMode::Quick,
            )
            .await
            .unwrap_err();
            let captured_404 = oa_404_handle.await.unwrap();
            assert!(
                captured_404
                    .body
                    .contains("\"model\":\"gpt-custom-2026-x\"")
            );
            assert!(err_404.contains("HTTP 404"));
            assert!(!err_404.contains(secret_key));

            drop(db);
            let _ = std::fs::remove_file(db_path);
        });
    }

    // Skenario 9, 10, 11: Primary failure, cross-provider fallback (OpenAI 503 -> Gemini 200), dan both failing
    #[test]
    fn scenario_09_10_11_cross_provider_fallback_and_bounded_failure() {
        runtime().block_on(async {
            let (db, db_path) = temp_db();
            let gateway = AIGateway::new();
            let stream_reg = StreamRegistry::new();

            let conv = conversation::create(&db, "Fallback Chat".to_string()).unwrap();
            message::create(
                &db,
                conv.id.clone(),
                "user".to_string(),
                "Explain resilient architecture".to_string(),
                None,
                None,
            )
            .unwrap();

            // 10. OpenAI 503 -> fallback ke Gemini 200 pada streaming!
            let (oa_503_url, oa_hits, oa_h) = spawn_single_mock(
                503,
                "application/json",
                r#"{"error":{"message":"Service overloaded"}}"#.to_string(),
            )
            .await;
            let (gm_200_url, gm_hits, gm_h) = spawn_single_mock(
                200,
                "text/event-stream",
                "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Recovered by Gemini Flash-Lite\"}]}}]}\n\n".to_string(),
            )
            .await;

            let mut registry = ProviderRegistry::new();
            registry
                .register_streaming(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{oa_503_url}/v1"), "sk-test"),
                    )),
                )
                .unwrap();
            registry
                .register_streaming(
                    PROVIDER_GEMINI,
                    "Google Gemini",
                    GeminiProvider::capabilities(),
                    Arc::new(GeminiProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{gm_200_url}/v1beta"), "AIzaTest"),
                    )),
                )
                .unwrap();

            save_routing(&db, &RoutingConfig::recommended_defaults());

            let mut events = Vec::new();
            let fb_resp = execute_streaming_with_registry(
                &db,
                &registry,
                &stream_reg,
                "stream-fb-1",
                &conv.id,
                AIResponseMode::Quick,
                |ev| events.push(ev),
            )
            .await
            .unwrap();
            let _ = oa_h.await;
            let gm_captured = gm_h.await.unwrap();

            assert_eq!(oa_hits.load(Ordering::SeqCst), 1);
            assert_eq!(gm_hits.load(Ordering::SeqCst), 1);
            assert_eq!(fb_resp.content, "Recovered by Gemini Flash-Lite");
            assert_eq!(fb_resp.provider, "Google Gemini");
            let meta = fb_resp.fallback.as_ref().unwrap();
            assert!(meta.fallback_used);
            assert_eq!(meta.primary_model, "gpt-6-luna");
            assert_eq!(meta.fallback_model.as_deref(), Some("gemini-3.5-flash-lite"));
            assert_eq!(meta.fallback_reason.as_deref(), Some("server_error_503"));
            assert_eq!(meta.final_outcome, "fallback_succeeded");
            assert!(gm_captured.body.contains("Explain resilient architecture"));

            // 9 & 11. Both primary (503) and fallback (502) fail -> tepat 1 percobaan per provider, tepat 1 terminal Error event
            let (p_fail_url, p_fail_hits, p_h) =
                spawn_single_mock(503, "application/json", "{}".to_string()).await;
            let (f_fail_url, f_fail_hits, f_h) =
                spawn_single_mock(502, "application/json", "{}".to_string()).await;

            let mut both_fail_reg = ProviderRegistry::new();
            both_fail_reg
                .register_streaming(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{p_fail_url}/v1"), "sk-test"),
                    )),
                )
                .unwrap();
            both_fail_reg
                .register_streaming(
                    PROVIDER_GEMINI,
                    "Google Gemini",
                    GeminiProvider::capabilities(),
                    Arc::new(GeminiProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{f_fail_url}/v1beta"), "AIzaTest"),
                    )),
                )
                .unwrap();

            let mut fail_events = Vec::new();
            let both_err = execute_streaming_with_registry(
                &db,
                &both_fail_reg,
                &stream_reg,
                "stream-both-fail",
                &conv.id,
                AIResponseMode::Quick,
                |ev| fail_events.push(ev),
            )
            .await
            .unwrap_err();
            let _ = p_h.await;
            let _ = f_h.await;

            assert_eq!(p_fail_hits.load(Ordering::SeqCst), 1);
            assert_eq!(f_fail_hits.load(Ordering::SeqCst), 1);
            assert!(both_err.contains("HTTP 502"));
            assert_eq!(fail_events.len(), 1);
            assert!(matches!(fail_events[0], StreamEvent::Error { .. }));

            drop(db);
            let _ = std::fs::remove_file(db_path);
        });
    }

    // Skenario 12 & 13: User cancellation saat stream berjalan & penanganan malformasi SSE tanpa fallback ganda
    #[test]
    fn scenario_12_13_user_cancellation_and_malformed_sse_handling() {
        runtime().block_on(async {
            let (db, db_path) = temp_db();
            let gateway = AIGateway::new();
            let stream_reg = Arc::new(StreamRegistry::new());

            let conv = conversation::create(&db, "Stream Lifecycle".to_string()).unwrap();
            message::create(
                &db,
                conv.id.clone(),
                "user".to_string(),
                "Stream test".to_string(),
                None,
                None,
            )
            .unwrap();
            save_routing(&db, &RoutingConfig::recommended_defaults());

            // 12. User membatalkan stream setelah chunk pertama -> stop seketika, StreamRegistry bersih, fallback TIDAK dipanggil
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let server_task = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let _ = read_http_request(&mut socket).await;
                let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
                let _ = socket.write_all(head.as_bytes()).await;
                let first = "data: {\"model\":\"gpt-6-luna\",\"choices\":[{\"delta\":{\"content\":\"FirstChunk\"}}]}\n\n";
                let _ = socket.write_all(first.as_bytes()).await;
                let _ = socket.flush().await;
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            });

            let fb_hits = Arc::new(AtomicUsize::new(0));
            let fb_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let fb_addr = fb_listener.local_addr().unwrap();
            let fb_hits_clone = fb_hits.clone();
            tokio::spawn(async move {
                if let Ok((mut s, _)) = fb_listener.accept().await {
                    fb_hits_clone.fetch_add(1, Ordering::SeqCst);
                    let _ = s.shutdown().await;
                }
            });

            let mut reg = ProviderRegistry::new();
            reg.register_streaming(
                PROVIDER_OPENAI,
                "OpenAI Direct",
                OpenAIProvider::capabilities(),
                Arc::new(OpenAIProvider::with_client(
                    gateway.http_client().clone(),
                    ProviderConfig::new(format!("http://{addr}/v1"), "sk-test"),
                )),
            )
            .unwrap();
            reg.register_streaming(
                PROVIDER_GEMINI,
                "Google Gemini",
                GeminiProvider::capabilities(),
                Arc::new(GeminiProvider::with_client(
                    gateway.http_client().clone(),
                    ProviderConfig::new(format!("http://{fb_addr}/v1beta"), "AIzaTest"),
                )),
            )
            .unwrap();

            let sr_for_cancel = stream_reg.clone();
            let mut cancel_events = Vec::new();
            let cancel_res = execute_streaming_with_registry(
                &db,
                &reg,
                &stream_reg,
                "cancel-me",
                &conv.id,
                AIResponseMode::Quick,
                |ev| {
                    if matches!(ev, StreamEvent::Chunk { .. }) {
                        sr_for_cancel.cancel("cancel-me");
                    }
                    cancel_events.push(ev);
                },
            )
            .await;
            server_task.abort();

            assert!(cancel_res.is_err());
            assert!(cancel_res.unwrap_err().to_lowercase().contains("cancelled"));
            assert!(!stream_reg.contains("cancel-me"));
            assert_eq!(fb_hits.load(Ordering::SeqCst), 0);
            assert_eq!(
                cancel_events
                    .iter()
                    .filter(|e| matches!(e, StreamEvent::Done { .. } | StreamEvent::Error { .. }))
                    .count(),
                1
            );

            // 13a. Malformed non-fatal SSE frame diabaikan dengan aman tanpa memutus frame valid berikutnya
            let (malformed_url, _, malformed_h) = spawn_single_mock(
                200,
                "text/event-stream",
                concat!(
                    "data: {\"model\":\"gpt-6-luna\",\"choices\":[{\"delta\":{\"content\":\"Partial \"}}]}\n\n",
                    "data: {CORRUPTED_JSON\n\n",
                    "data: {\"model\":\"gpt-6-luna\",\"choices\":[{\"delta\":{\"content\":\"Recovered\"}}]}\n\n",
                    "data: [DONE]\n\n"
                )
                .to_string(),
            )
            .await;
            let mut malformed_reg = ProviderRegistry::new();
            malformed_reg
                .register_streaming(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{malformed_url}/v1"), "sk-test"),
                    )),
                )
                .unwrap();
            let malformed_ok = execute_streaming_with_registry(
                &db,
                &malformed_reg,
                &stream_reg,
                "malformed-sse-ok",
                &conv.id,
                AIResponseMode::Quick,
                |_| {},
            )
            .await
            .unwrap();
            let _ = malformed_h.await;
            assert_eq!(malformed_ok.content, "Partial Recovered");

            // 13b. Interupsi jaringan di tengah stream (koneksi TCP terputus sebelum Content-Length selesai sesudah chunk parsial):
            // mengembalikan error jaringan bersih, tepat 1 terminal Error event, StreamRegistry dibersihkan, dan TIDAK memicu fallback!
            let drop_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let drop_addr = drop_listener.local_addr().unwrap();
            let drop_task = tokio::spawn(async move {
                let (mut socket, _) = drop_listener.accept().await.unwrap();
                let _ = read_http_request(&mut socket).await;
                let partial_chunk = "data: {\"model\":\"gpt-6-luna\",\"choices\":[{\"delta\":{\"content\":\"Partial \"}}]}\n\n";
                let truncated_resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: 4096\r\nConnection: close\r\n\r\n{partial_chunk}"
                );
                let _ = socket.write_all(truncated_resp.as_bytes()).await;
                let _ = socket.flush().await;
                drop(socket);
            });

            let mut drop_reg = ProviderRegistry::new();
            drop_reg
                .register_streaming(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("http://{drop_addr}/v1"), "sk-test"),
                    )),
                )
                .unwrap();
            drop_reg
                .register_streaming(
                    PROVIDER_GEMINI,
                    "Google Gemini",
                    GeminiProvider::capabilities(),
                    Arc::new(GeminiProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("http://{fb_addr}/v1beta"), "AIzaTest"),
                    )),
                )
                .unwrap();

            let mut bad_events = Vec::new();
            let bad_res = execute_streaming_with_registry(
                &db,
                &drop_reg,
                &stream_reg,
                "interrupted-sse",
                &conv.id,
                AIResponseMode::Quick,
                |ev| bad_events.push(ev),
            )
            .await;
            let _ = drop_task.await;

            assert!(bad_res.is_err());
            assert_eq!(fb_hits.load(Ordering::SeqCst), 0); // Tidak boleh fallback sesudah chunk parsial terkirim!
            assert!(!stream_reg.contains("interrupted-sse"));
            assert_eq!(
                bad_events
                    .iter()
                    .filter(|e| matches!(e, StreamEvent::Done { .. } | StreamEvent::Error { .. }))
                    .count(),
                1
            );

            drop(db);
            let _ = std::fs::remove_file(db_path);
        });
    }

    // Skenario 15, 16, 17, 18, 20: Multi-turn conversation, Personal Memory lintas provider, UserPreferences, Title generation, & Settings/Catalog contract
    #[test]
    fn scenario_15_16_17_18_20_memory_preferences_multiturn_titles_and_catalog_across_providers() {
        runtime().block_on(async {
            let (db, db_path) = temp_db();
            let gateway = AIGateway::new();

            // 17. Simpan UserPreferences kustom
            preferences::save(
                &db,
                &UserPreferences {
                    language: PreferredLanguage::Id,
                    communication_style: CommunicationStyle::Professional,
                    response_detail: ResponseDetail::Concise,
                    learning_level: LearningLevel::Advanced,
                    step_by_step: true,
                },
            )
            .unwrap();

            // 15 & 16. Percakapan pertama di OpenAI mengekstrak Personal Memory ("Nama saya Rasta...")
            let conv_1 = conversation::create(&db, "Chat 1".to_string()).unwrap();
            message::create(
                &db,
                conv_1.id.clone(),
                "user".to_string(),
                "Nama saya Rasta. Saya sedang membangun aplikasi desktop Rust bernama Aera.".to_string(),
                None,
                None,
            )
            .unwrap();

            let (oa_url, _, oa_h) = spawn_single_mock(
                200,
                "application/json",
                r#"{"model":"gpt-6-luna","choices":[{"message":{"content":"Salam kenal Rasta!"}}]}"#
                    .to_string(),
            )
            .await;

            // Percakapan kedua multi-turn di Google Gemini harus mewarisi Personal Memory + UserPreferences + riwayat multi-turn
            let conv_2 = conversation::create(&db, "New conversation".to_string()).unwrap();
            message::create(
                &db,
                conv_2.id.clone(),
                "user".to_string(),
                "Halo Aera".to_string(),
                None,
                None,
            )
            .unwrap();
            message::create(
                &db,
                conv_2.id.clone(),
                "assistant".to_string(),
                "Halo! Ada yang bisa dibantu?".to_string(),
                Some("gemini-3.8-flash".to_string()),
                Some("conversation".to_string()),
            )
            .unwrap();
            message::create(
                &db,
                conv_2.id.clone(),
                "user".to_string(),
                "Bantu optimasi kode Rust di proyek Aera saya".to_string(),
                None,
                None,
            )
            .unwrap();

            let (gm_url, _, gm_h) = spawn_single_mock(
                200,
                "application/json",
                r#"{"candidates":[{"content":{"role":"model","parts":[{"text":"Siap Rasta, mari optimasi Rust di Aera."}]}}]}"#
                    .to_string(),
            )
            .await;

            // 18. Mock server ketiga untuk Conversation Title Generation via Gemini / OpenAI
            let (title_url, _, title_h) = spawn_single_mock(
                200,
                "application/json",
                r#"{"model":"gpt-6-luna","choices":[{"message":{"content":"\"Optimasi Kode Rust Aera\""}}]}"#
                    .to_string(),
            )
            .await;

            let mut registry = ProviderRegistry::new();
            registry
                .register_streaming(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{oa_url}/v1"), "sk-oa"),
                    )),
                )
                .unwrap();
            registry
                .register_streaming(
                    PROVIDER_GEMINI,
                    "Google Gemini",
                    GeminiProvider::capabilities(),
                    Arc::new(GeminiProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{gm_url}/v1beta"), "AIzaGm"),
                    )),
                )
                .unwrap();

            save_routing(&db, &RoutingConfig::recommended_defaults());

            // Turn 1 pada OpenAI (Quick)
            let resp_1 = execute_non_streaming_with_registry(
                &db,
                &gateway,
                &registry,
                &conv_1.id,
                AIResponseMode::Quick,
            )
            .await
            .unwrap();
            assert_eq!(resp_1.content, "Salam kenal Rasta!");
            let oa_cap = oa_h.await.unwrap();
            assert!(oa_cap.body.contains("Respond in Indonesian."));
            assert!(oa_cap.body.contains("professional tone"));

            // Turn 2 multi-turn pada Google Gemini (Conversation) -> memverifikasi lintas-provider Memory & Preferences!
            let resp_2 = execute_non_streaming_with_registry(
                &db,
                &gateway,
                &registry,
                &conv_2.id,
                AIResponseMode::Conversation,
            )
            .await
            .unwrap();
            assert_eq!(resp_2.content, "Siap Rasta, mari optimasi Rust di Aera.");
            let gm_cap = gm_h.await.unwrap();
            assert!(gm_cap.body.contains("User's name is Rasta"));
            assert!(gm_cap.body.contains("Respond in Indonesian."));
            assert!(gm_cap.body.contains("professional tone"));
            // Pastikan role assistant dipetakan ke "model" pada Gemini multi-turn
            assert!(gm_cap.body.contains("\"role\":\"model\""));

            // 18. Conversation Title Generation lintas provider (bukan hanya TokenMurah!)
            let mut title_reg = ProviderRegistry::new();
            title_reg
                .register_streaming(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{title_url}/v1"), "sk-oa"),
                    )),
                )
                .unwrap();
            let generated_title = summarize_title_with_registry(
                &db,
                &gateway,
                &title_reg,
                "Bantu optimasi kode Rust di proyek Aera saya",
                Some("Siap Rasta"),
            )
            .await;
            let _ = title_h.await;
            assert_eq!(generated_title, "Optimasi Kode Rust Aera");

            // 20. Kontrak data Provider Settings & Unified Catalog (tanpa ekspos API key)
            let cred_store = InMemoryCredentialStore::new();
            cred_store.save(PROVIDER_OPENAI, "sk-live-secret").unwrap();
            cred_store.save(PROVIDER_GEMINI, "AIzaLiveSecret").unwrap();

            let statuses = list_credential_statuses(&cred_store, |p| {
                if p == PROVIDER_OPENAI {
                    Some(true)
                } else {
                    None
                }
            })
            .unwrap();
            assert_eq!(statuses.len(), 3);
            let serialized_statuses = serde_json::to_string(&statuses).unwrap();
            assert!(!serialized_statuses.contains("sk-live-secret"));
            assert!(!serialized_statuses.contains("AIzaLiveSecret"));

            let mut dyn_map = BTreeMap::new();
            dyn_map.insert(
                PROVIDER_TOKENMURAH.to_string(),
                vec!["gpt-4o-mini".to_string()],
            );
            let unified = catalog::build_unified_catalog(
                |p| cred_store.has(p).unwrap_or(false),
                &dyn_map,
            );
            assert!(unified.iter().any(|m| m.id == "openai:gpt-6-luna" && m.available));
            assert!(unified.iter().any(|m| m.id == "gemini:gemini-3.8-flash" && m.available));
            assert!(unified.iter().any(|m| m.id == "tokenmurah:gpt-4o-mini" && !m.available));

            assert!(
                RoutingConfig::recommended_defaults()
                    .validate_with_credentials(|p| cred_store.has(p).unwrap_or(false))
                    .is_ok()
            );

            drop(db);
            let _ = std::fs::remove_file(db_path);
        });
    }

    // Tes API nyata bersifat opsional dan TIDAK PERNAH dijalankan secara otomatis kecuali diminta eksplisit.
    #[test]
    #[ignore = "Optional live API verification — run manually only with configured credentials and AERA_RUN_LIVE_API_TESTS=1"]
    fn optional_live_multi_provider_smoke_test() {
        if std::env::var("AERA_RUN_LIVE_API_TESTS").as_deref() != Ok("1") {
            return;
        }
        // Disediakan khusus untuk verifikasi manual developer bila kredensial nyata disiapkan.
    }
}

#[cfg(test)]
mod provider_variant_integration_tests {
    use super::*;
    use crate::ai::providers::adapters::{
        ProviderConfig, gemini::GeminiProvider, openai::OpenAIProvider,
        tokenmurah::TokenMurahProvider,
    };
    use crate::ai::providers::{
        PROVIDER_GEMINI, PROVIDER_OPENAI, PROVIDER_TOKENMURAH, ProviderCapabilities,
    };
    use crate::ai::routing::ModelRoute;
    use crate::commands::variant::{
        create_variant_with_store, delete_variant_with_store, inspect_variant_routing_impact,
        list_variants_with_store, set_variant_enabled_with_store, update_variant_with_store,
    };
    use crate::database::repositories::conversation;
    use crate::security::InMemoryCredentialStore;
    use std::path::PathBuf;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use uuid::Uuid;

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap()
    }

    fn temp_db() -> (Database, PathBuf) {
        let path = std::env::temp_dir().join(format!("aera_pv_int_{}.db", Uuid::new_v4()));
        let db = Database::new(&path).expect("failed to init test db");
        (db, path)
    }

    async fn spawn_concurrent_capturing_mock(
        expected_requests: usize,
        reply_prefix: &'static str,
    ) -> (String, tokio::task::JoinHandle<Vec<(String, String)>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let handle = tokio::spawn(async move {
            let mut captured = Vec::new();
            for _ in 0..expected_requests {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = Vec::with_capacity(4096);
                let mut temp = [0u8; 2048];
                let mut header_end = None;
                let mut content_length = 0usize;

                loop {
                    let n = socket.read(&mut temp).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&temp[..n]);
                    if header_end.is_none() {
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            let end = pos + 4;
                            header_end = Some(end);
                            let h = String::from_utf8_lossy(&buf[..end]);
                            for line in h.lines() {
                                if let Some(rest) =
                                    line.to_ascii_lowercase().strip_prefix("content-length:")
                                {
                                    content_length = rest.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                    }
                    if let Some(end) = header_end {
                        if buf.len() >= end + content_length {
                            break;
                        }
                    }
                }

                let end = header_end.unwrap_or(buf.len());
                let headers = String::from_utf8_lossy(&buf[..end]).to_string();
                let auth_header = headers
                    .lines()
                    .find(|l| {
                        l.to_ascii_lowercase().starts_with("authorization:")
                            || l.to_ascii_lowercase().starts_with("x-goog-api-key:")
                    })
                    .unwrap_or("")
                    .to_string();
                let req_line = headers.lines().next().unwrap_or("").to_string();
                let is_models_req =
                    headers.contains("/models HTTP") || req_line.starts_with("GET /v1/models");
                captured.push((req_line, auth_header.clone()));

                let body = if is_models_req {
                    if auth_header.contains("key-A") {
                        r#"{"data":[{"id":"gpt-4o-mini"}]}"#.to_string()
                    } else {
                        r#"{"data":[{"id":"gpt-6.1-sol"},{"id":"gpt-4o-mini"}]}"#.to_string()
                    }
                } else {
                    format!(
                        r#"{{"choices":[{{"message":{{"content":"{reply_prefix} ({auth_header})"}}}}]}}"#
                    )
                };

                let raw = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(raw.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
            captured
        });

        (format!("http://{addr}/v1"), handle)
    }

    #[test]
    fn lifecycle_crud_rename_disable_and_safe_routing_deletion_for_variants() {
        let (db, path) = temp_db();
        let store = InMemoryCredentialStore::new();

        // Buat 3 varian TokenMurah (>2 varian di bawah provider yang sama!) & 2 varian OpenAI
        let tm_cheap = create_variant_with_store(
            &db,
            &store,
            PROVIDER_TOKENMURAH,
            "TokenMurah Cheap",
            Some("Budget billing key"),
            "sk-tm-cheap",
            true,
        )
        .unwrap();
        let tm_perf = create_variant_with_store(
            &db,
            &store,
            PROVIDER_TOKENMURAH,
            "TokenMurah Performance",
            None,
            "sk-tm-perf",
            true,
        )
        .unwrap();
        let _tm_exp = create_variant_with_store(
            &db,
            &store,
            PROVIDER_TOKENMURAH,
            "TokenMurah Experimental",
            None,
            "sk-tm-exp",
            true,
        )
        .unwrap();
        let oa_personal = create_variant_with_store(
            &db,
            &store,
            PROVIDER_OPENAI,
            "OpenAI Personal",
            None,
            "sk-oa-personal",
            true,
        )
        .unwrap();

        // Validasi rename mempertahankan UUID & kredensial
        let renamed = update_variant_with_store(
            &db,
            &store,
            &tm_cheap.id,
            "TokenMurah Saver",
            Some("Updated description"),
            None,
        )
        .unwrap();
        assert_eq!(renamed.id, tm_cheap.id);
        assert_eq!(renamed.name, "TokenMurah Saver");
        assert_eq!(
            store.get_variant(&tm_cheap.id).unwrap().as_deref(),
            Some("sk-tm-cheap")
        );

        // Disable TIDAK boleh menghapus kredensial
        let disabled = set_variant_enabled_with_store(&db, &store, &tm_perf.id, false).unwrap();
        assert!(!disabled.enabled);
        assert!(disabled.configured);
        assert_eq!(
            store.get_variant(&tm_perf.id).unwrap().as_deref(),
            Some("sk-tm-perf")
        );
        // Re-enable kembali
        let reenabled = set_variant_enabled_with_store(&db, &store, &tm_perf.id, true).unwrap();
        assert!(reenabled.enabled);

        // Simpan routing yang merujuk ke tm_cheap (Quick primary) dan oa_personal (Deep fallback)
        let routing = RoutingConfig {
            quick: ModelRoute {
                provider: PROVIDER_TOKENMURAH.to_string(),
                variant_id: Some(tm_cheap.id.clone()),
                model: "gpt-4o-mini".to_string(),
                fallback_provider: Some(PROVIDER_OPENAI.to_string()),
                fallback_variant_id: Some(oa_personal.id.clone()),
                fallback_model: Some("gpt-6-luna".to_string()),
                attachment_mode: Default::default(),
                attachment_provider: None,
                attachment_variant_id: None,
                attachment_model: None,
            },
            conversation: ModelRoute {
                provider: PROVIDER_TOKENMURAH.to_string(),
                variant_id: Some(tm_perf.id.clone()),
                model: "gpt-4o-mini".to_string(),
                fallback_provider: None,
                fallback_variant_id: None,
                fallback_model: None,
                attachment_mode: Default::default(),
                attachment_provider: None,
                attachment_variant_id: None,
                attachment_model: None,
            },
            deep: ModelRoute {
                provider: PROVIDER_OPENAI.to_string(),
                variant_id: Some(oa_personal.id.clone()),
                model: "gpt-6.1-sol".to_string(),
                fallback_provider: Some(PROVIDER_TOKENMURAH.to_string()),
                fallback_variant_id: Some(tm_cheap.id.clone()),
                fallback_model: Some("gpt-4o-mini".to_string()),
                attachment_mode: Default::default(),
                attachment_provider: None,
                attachment_variant_id: None,
                attachment_model: None,
            },
        };
        settings::set(
            &db,
            ROUTING_SETTING_KEY,
            &serde_json::to_string(&routing).unwrap(),
        )
        .unwrap();

        let impact = inspect_variant_routing_impact(&db, &tm_cheap.id).unwrap();
        assert_eq!(impact.len(), 2);

        // Hapus tanpa clear_routing_references harus DITOLAK agar tidak merusak routing!
        assert!(delete_variant_with_store(&db, &store, &tm_cheap.id, false).is_err());
        assert!(store.has_variant(&tm_cheap.id).unwrap());

        // Hapus dengan konfirmasi (clear_routing_references = true) membersihkan routing & kredensial secara atomik!
        delete_variant_with_store(&db, &store, &tm_cheap.id, true).unwrap();
        assert!(!store.has_variant(&tm_cheap.id).unwrap());
        assert!(
            !list_variants_with_store(&db, &store)
                .unwrap()
                .iter()
                .any(|v| v.id == tm_cheap.id)
        );

        let updated_routing: RoutingConfig =
            serde_json::from_str(&settings::get(&db, ROUTING_SETTING_KEY).unwrap().unwrap())
                .unwrap();
        assert_eq!(updated_routing.quick.variant_id, None);
        assert_eq!(updated_routing.quick.model, "gpt-4o-mini"); // Model ID tidak diubah diam-diam!
        assert_eq!(updated_routing.deep.fallback_variant_id, None);
        assert_eq!(updated_routing.deep.fallback_provider, None);

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn concurrent_requests_with_two_variants_on_single_shared_adapter_never_mix_credentials() {
        runtime().block_on(async {
            let (db, path) = temp_db();
            let store = InMemoryCredentialStore::new();
            let gateway = AIGateway::new();

            let (base_url, server_handle) = spawn_concurrent_capturing_mock(2, "OK").await;

            let v_a = create_variant_with_store(
                &db,
                &store,
                PROVIDER_OPENAI,
                "OpenAI Personal",
                None,
                "sk-personal-key-A",
                true,
            )
            .unwrap();
            let v_b = create_variant_with_store(
                &db,
                &store,
                PROVIDER_OPENAI,
                "OpenAI Work",
                None,
                "sk-work-key-B",
                true,
            )
            .unwrap();

            // Hanya SATU shared OpenAIProvider adapter didaftarkan untuk kedua varian!
            let mut registry = ProviderRegistry::new();
            registry
                .register_shared_adapter(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::shared(base_url),
                    )),
                )
                .unwrap();
            for v in [&v_a, &v_b] {
                registry
                    .register_variant(crate::ai::providers::RegisteredVariant {
                        id: v.id.clone(),
                        provider_id: v.provider_id.clone(),
                        name: v.name.clone(),
                        base_url: None,
                        enabled: v.enabled,
                        configured: v.configured,
                    })
                    .unwrap();
            }

            let bound_a = Arc::new(registry.resolve_variant_provider(&v_a.id, &store).unwrap());
            let bound_b = Arc::new(registry.resolve_variant_provider(&v_b.id, &store).unwrap());

            // Debug output tidak pernah membocorkan API key
            assert!(!format!("{:?}", bound_a).contains("sk-personal-key-A"));
            assert!(!format!("{:?}", bound_b).contains("sk-work-key-B"));

            let req_a = AIRequest::new(
                vec![AIMessage {
                    role: "user".to_string(),
                    content: "Hello Personal".to_string(),
                }],
                "gpt-6-luna",
            );
            let req_b = AIRequest::new(
                vec![AIMessage {
                    role: "user".to_string(),
                    content: "Hello Work".to_string(),
                }],
                "gpt-6.1-sol",
            );

            let gw_a = AIGateway::new();
            let gw_b = AIGateway::new();
            let ba = bound_a.clone();
            let bb = bound_b.clone();
            let task_a =
                tokio::spawn(async move { gw_a.generate_with_provider(ba.as_ref(), req_a).await });
            let task_b =
                tokio::spawn(async move { gw_b.generate_with_provider(bb.as_ref(), req_b).await });
            let (res_a, res_b) = (task_a.await.unwrap(), task_b.await.unwrap());
            let captured = server_handle.await.unwrap();

            let resp_a = res_a.unwrap();
            let resp_b = res_b.unwrap();
            assert_eq!(resp_a.variant_id.as_deref(), Some(v_a.id.as_str()));
            assert_eq!(resp_b.variant_id.as_deref(), Some(v_b.id.as_str()));
            assert!(resp_a.content.contains("sk-personal-key-A"));
            assert!(!resp_a.content.contains("sk-work-key-B"));
            assert!(resp_b.content.contains("sk-work-key-B"));
            assert!(!resp_b.content.contains("sk-personal-key-A"));
            assert_eq!(captured.len(), 2);

            drop(db);
            let _ = std::fs::remove_file(path);
        });
    }

    #[test]
    fn per_variant_model_listing_and_caching_are_strictly_isolated() {
        runtime().block_on(async {
            let (db, path) = temp_db();
            let store = InMemoryCredentialStore::new();
            let gateway = AIGateway::new();

            let v_a = create_variant_with_store(
                &db,
                &store,
                PROVIDER_OPENAI,
                "OpenAI Free Tier",
                None,
                "key-A",
                true,
            )
            .unwrap();
            let v_b = create_variant_with_store(
                &db,
                &store,
                PROVIDER_OPENAI,
                "OpenAI Pro Tier",
                None,
                "key-B",
                true,
            )
            .unwrap();

            // Mock hanya 1 hit ke OpenAI `/v1/models` melalui build_variant_catalog langsung setelah refresh per varian
            let (base_url, server_handle) = spawn_concurrent_capturing_mock(2, "LIST").await;
            let adapter = OpenAIProvider::with_client(
                gateway.http_client().clone(),
                ProviderConfig::shared(base_url),
            );

            let models_a = adapter
                .list_models_for_key(&store.get_variant(&v_a.id).unwrap().unwrap())
                .await
                .unwrap();
            save_cached_variant_models(&db, &v_a.id, &models_a);

            let models_b = adapter
                .list_models_for_key(&store.get_variant(&v_b.id).unwrap().unwrap())
                .await
                .unwrap();
            save_cached_variant_models(&db, &v_b.id, &models_b);
            let _ = server_handle.await;

            let cat_a = catalog::build_variant_catalog(
                PROVIDER_OPENAI,
                &v_a.id,
                &load_cached_variant_models(&db, &v_a.id).unwrap(),
                true,
                true,
            )
            .unwrap();
            let cat_b = catalog::build_variant_catalog(
                PROVIDER_OPENAI,
                &v_b.id,
                &load_cached_variant_models(&db, &v_b.id).unwrap(),
                true,
                true,
            )
            .unwrap();

            // Untuk varian Free Tier (`key-A`), gpt-4o-mini terverifikasi sedangkan gpt-6.1-sol tetap ditandai UNVERIFIED!
            assert!(
                cat_a
                    .iter()
                    .find(|m| m.api_model_id == "gpt-4o-mini")
                    .unwrap()
                    .verified
            );
            assert!(
                !cat_a
                    .iter()
                    .find(|m| m.api_model_id == "gpt-6.1-sol")
                    .unwrap()
                    .verified
            );
            // Untuk varian Pro Tier (`key-B`), keduanya terverifikasi!
            assert!(
                cat_b
                    .iter()
                    .find(|m| m.api_model_id == "gpt-6.1-sol")
                    .unwrap()
                    .verified
            );

            // Tes juga non-streaming execution via execute_non_streaming_with_variants menolak varian disabled
            set_variant_enabled_with_store(&db, &store, &v_a.id, false).unwrap();
            let conv = conversation::create(&db, "Variant Disabled Test".to_string()).unwrap();
            message::create(
                &db,
                conv.id.clone(),
                "user".to_string(),
                "Test disabled variant".to_string(),
                None,
                None,
            )
            .unwrap();
            let routing = RoutingConfig {
                quick: ModelRoute {
                    provider: PROVIDER_OPENAI.to_string(),
                    variant_id: Some(v_a.id.clone()),
                    model: "gpt-4o-mini".to_string(),
                    fallback_provider: None,
                    fallback_variant_id: None,
                    fallback_model: None,
                    attachment_mode: Default::default(),
                    attachment_provider: None,
                    attachment_variant_id: None,
                    attachment_model: None,
                },
                conversation: RoutingConfig::recommended_defaults().conversation,
                deep: RoutingConfig::recommended_defaults().deep,
            };
            settings::set(
                &db,
                ROUTING_SETTING_KEY,
                &serde_json::to_string(&routing).unwrap(),
            )
            .unwrap();

            let err = execute_non_streaming_with_variants(
                &db,
                &gateway,
                &store,
                &conv.id,
                AIResponseMode::Quick,
            )
            .await
            .unwrap_err();
            assert!(err.contains("disabled"));

            // Ensure unused imports for TokenMurahProvider & GeminiProvider aren't flagged while confirming adapter symbols
            let _ = std::mem::size_of::<TokenMurahProvider>();
            let _ = std::mem::size_of::<GeminiProvider>();
            let _ = PROVIDER_TOKENMURAH;
            let _ = PROVIDER_GEMINI;
            let _ = ProviderCapabilities::full();

            drop(db);
            let _ = std::fs::remove_file(path);
        });
    }

    #[test]
    fn compacts_long_conversation_history_and_truncates_old_turns() {
        let mut history = Vec::new();
        for i in 0..24 {
            let role = if i % 2 == 0 { "user" } else { "assistant" };
            let content = if i == 16 {
                "x".repeat(3000)
            } else {
                format!("Message number {i}")
            };
            history.push(AIMessage {
                role: role.to_string(),
                content,
            });
        }

        let (kept, summary) = compact_conversation_history(history);
        assert_eq!(kept.len(), HISTORY_MAX_MESSAGES);
        assert_eq!(kept.last().unwrap().content, "Message number 23");
        // Message 16 is inside the 16-message window (indices 8..24), but outside the latest 4 turns (20..24)
        let msg16 = kept.iter().find(|m| m.content.contains("[truncated earlier message]"));
        assert!(msg16.is_some());
        let summary_text = summary.expect("expected summary for 8 dropped messages");
        assert!(summary_text.contains("8 older messages compacted"));
        assert!(summary_text.contains("Message number 0"));
    }
}
