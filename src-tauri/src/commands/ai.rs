
use std::collections::HashMap;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use serde::Serialize;
use tauri::State;
use tauri::ipc::Channel;
use crate::ai::providers::mock::MockProvider;

use crate::ai::{
    gateway::AIGateway,
    providers::{
        AIMessage, AIRequest, AIResponse, AIResponseMode, ProviderRegistry,
        adapters::{ProviderConfig, tokenmurah::TokenMurahProvider},
    },
    routing::RoutingConfig,
};

use crate::database::repositories::settings;
use crate::security;
use crate::state::AppState;

// Membuat provider TokenMurah dengan API key dari Keychain
fn create_tokenmurah_provider(
    api_key: String,
) -> TokenMurahProvider {
    TokenMurahProvider::new(ProviderConfig {
        base_url: "https://tokenmurah.net/v1".to_string(),
        api_key,
    })
}

#[tauri::command]
pub async fn generate_ai_response(
    message: String,
    mode: AIResponseMode,
    app_state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
) -> Result<AIResponse, String> {

    // 1. Ambil konfigurasi routing dari SQLite
    let saved_config = settings::get(&app_state.database, "ai.routing")?
        .ok_or_else(|| "AI routing configuration belum disimpan".to_string())?;

    // 2. Ubah JSON menjadi RoutingConfig
    let config: RoutingConfig = serde_json::from_str(&saved_config)
        .map_err(|error| format!("Invalid routing configuration: {error}"))?;

    config.validate()?;

    // 3. Tentukan model berdasarkan mode Quick, Conversation, atau Deep
    let route = config.get_route(mode).clone();

    // 4. Ambil API key dari Keychain
    let api_key = security::get_api_key("tokenmurah")?
        .ok_or_else(|| "TokenMurah API key belum tersimpan".to_string())?;

    // 5. Buat provider dan daftarkan ke registry
    match route.provider.as_str() {
        "tokenmurah" => {
            let provider = Arc::new(
                create_tokenmurah_provider(api_key)
            );

            let mut registry = ProviderRegistry::new();

            registry.register(
                "tokenmurah".to_string(),
                provider,
            );

            // 6. Ambil provider utama dari registry
            let primary_provider = registry
                .get(&route.provider)
                .map_err(|error| error.to_string())?;

            // 7. Siapkan request untuk model utama
            let primary_request = AIRequest {
                messages: vec![AIMessage {
                    role: "user".to_string(),
                    content: message.clone(),
                }],
                model: route.model,
            };

            // 8. Siapkan fallback jika dikonfigurasi
            let fallback = match (
                route.fallback_provider,
                route.fallback_model,
            ) {
                (Some(provider_id), Some(model)) => {
                    let fallback_provider = registry
                        .get(&provider_id)
                        .map_err(|error| error.to_string())?;

                    let fallback_request = AIRequest {
                        messages: vec![AIMessage {
                            role: "user".to_string(),
                            content: message.clone(),
                        }],
                        model,
                    };

                    Some((fallback_provider, fallback_request))
                }

                (None, None) => None,

                // Konfigurasi tidak lengkap
                _ => {
                    return Err(
                        "Konfigurasi fallback tidak lengkap".to_string()
                    );
                }
            };

            // 9. Jalankan Gateway dengan mekanisme fallback
            gateway
                .generate_with_fallback(
                    primary_provider.as_ref(),
                    fallback.as_ref().map(
                        |(provider, request)| {
                            (provider.as_ref(), request.clone())
                        }
                    ),
                    primary_request,
                )
                .await
                .map_err(|error| {
                    format!("AI request failed: {error:?}")
                })
        }

        unsupported => Err(format!(
            "Provider '{}' belum didukung oleh AI Gateway",
            unsupported
        )),
    }
}

// Menyimpan status pembatalan untuk stream AI yang sedang berjalan
pub struct StreamRegistry {
    active: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl StreamRegistry {
    pub fn new() -> Self {
        Self {
            active: Mutex::new(HashMap::new()),
        }
    }

    fn register(&self, stream_id: &str) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        if let Ok(mut map) = self.active.lock() {
            map.insert(stream_id.to_string(), Arc::clone(&flag));
        }
        flag
    }

    fn cancel(&self, stream_id: &str) -> bool {
        if let Ok(map) = self.active.lock() {
            if let Some(flag) = map.get(stream_id) {
                flag.store(true, Ordering::SeqCst);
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
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    Chunk { delta: String },
    Done { response: AIResponse },
    Error { message: String },
}

#[tauri::command]
pub async fn generate_ai_response_stream(
    stream_id: String,
    message: String,
    mode: AIResponseMode,
    on_event: Channel<StreamEvent>,
    app_state: State<'_, AppState>,
    stream_registry: State<'_, Arc<StreamRegistry>>,
) -> Result<AIResponse, String> {
    let saved_config = settings::get(&app_state.database, "ai.routing")?
        .ok_or_else(|| "AI routing configuration has not been saved yet. Configure Model Routing in Settings.".to_string())?;

    let config: RoutingConfig = serde_json::from_str(&saved_config)
        .map_err(|error| format!("Invalid routing configuration: {error}"))?;

    config.validate()?;

    let route = config.get_route(mode).clone();

    let api_key = security::get_api_key("tokenmurah")?
        .ok_or_else(|| "TokenMurah API key is not configured. Add it in Settings.".to_string())?;

    if route.provider.as_str() != "tokenmurah" {
        return Err(format!(
            "Provider '{}' belum didukung oleh AI Gateway",
            route.provider
        ));
    }

    let provider = create_tokenmurah_provider(api_key);
    let cancel_flag = stream_registry.register(&stream_id);
    let mut emitted_any_chunk = false;

    let primary_request = AIRequest {
        messages: vec![AIMessage {
            role: "user".to_string(),
            content: message.clone(),
        }],
        model: route.model,
    };

    let primary_result = provider
        .generate_stream(primary_request, |delta| {
            if cancel_flag.load(Ordering::SeqCst) {
                return false;
            }
            emitted_any_chunk = true;
            let _ = on_event.send(StreamEvent::Chunk {
                delta: delta.to_string(),
            });
            true
        })
        .await;

    let final_result = match primary_result {
        Ok(response) => Ok(response),
        Err(primary_error) => {
            let cancelled = cancel_flag.load(Ordering::SeqCst);
            if !cancelled
                && !emitted_any_chunk
                && primary_error.is_retryable()
                && route.fallback_provider.as_deref() == Some("tokenmurah")
            {
                if let Some(fallback_model) = route.fallback_model {
                    let fallback_request = AIRequest {
                        messages: vec![AIMessage {
                            role: "user".to_string(),
                            content: message,
                        }],
                        model: fallback_model,
                    };
                    provider
                        .generate_stream(fallback_request, |delta| {
                            if cancel_flag.load(Ordering::SeqCst) {
                                return false;
                            }
                            emitted_any_chunk = true;
                            let _ = on_event.send(StreamEvent::Chunk {
                                delta: delta.to_string(),
                            });
                            true
                        })
                        .await
                } else {
                    Err(primary_error)
                }
            } else {
                Err(primary_error)
            }
        }
    };

    stream_registry.remove(&stream_id);

    match final_result {
        Ok(response) => {
            let _ = on_event.send(StreamEvent::Done {
                response: response.clone(),
            });
            Ok(response)
        }
        Err(error) => {
            let msg = format!("AI stream failed: {error:?}");
            let _ = on_event.send(StreamEvent::Error {
                message: msg.clone(),
            });
            Err(msg)
        }
    }
}

#[tauri::command]
pub fn cancel_ai_stream(
    stream_id: String,
    stream_registry: State<'_, Arc<StreamRegistry>>,
) -> bool {
    stream_registry.cancel(&stream_id)
}

// Mengambil daftar model TokenMurah untuk halaman pengaturan
#[tauri::command]
pub async fn list_tokenmurah_models() -> Result<Vec<String>, String> {
    let api_key = security::get_api_key("tokenmurah")?
        .ok_or_else(|| "TokenMurah API key belum tersimpan".to_string())?;

    let provider = create_tokenmurah_provider(api_key);

    provider.list_models().await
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
        let request = AIRequest {
            messages: vec![AIMessage {
                role: "user".to_string(),
                content: message,
            }],
            model: model.to_string(),
        };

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
