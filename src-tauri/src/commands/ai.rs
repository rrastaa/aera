use crate::ai::providers::mock::MockProvider;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tauri::State;
use tauri::ipc::Channel;

use crate::ai::{
    gateway::{self, AIGateway},
    identity, preferences,
    providers::{
        AIMessage, AIRequest, AIResponse, AIResponseMode, ProviderRegistry, StreamCancelToken,
        StreamProvider,
        adapters::{ProviderConfig, tokenmurah::TokenMurahProvider},
    },
    routing::RoutingConfig,
};

use crate::database::{
    Database,
    repositories::{message, settings},
};
use crate::security;
use crate::state::AppState;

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
        .map(|item| AIMessage {
            role: item.role,
            content: item.content,
        })
        .collect())
}

// Menyusun payload pesan lengkap (identitas sistem AERA + preferensi pengguna + riwayat kronologis SQLite)
fn build_request_messages(
    database: &Database,
    conversation_id: &str,
) -> Result<Vec<AIMessage>, String> {
    let history = load_conversation_history(database, conversation_id)?;
    let user_preferences = preferences::load(database)?;
    Ok(identity::with_system_identity_and_preferences(
        history,
        &user_preferences,
    ))
}

// Menyusun AIRequest agar jalur streaming dan non-streaming selalu menyertakan system prompt AERA
fn build_ai_request(messages: Vec<AIMessage>, model: String) -> AIRequest {
    AIRequest { messages, model }
}

// Membuat provider TokenMurah dengan API key dari Keychain
fn create_tokenmurah_provider(api_key: String) -> TokenMurahProvider {
    TokenMurahProvider::new(ProviderConfig {
        base_url: "https://tokenmurah.net/v1".to_string(),
        api_key,
    })
}

#[tauri::command]
pub async fn generate_ai_response(
    conversation_id: String,
    mode: AIResponseMode,
    app_state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
) -> Result<AIResponse, String> {
    // 1. Muat riwayat percakapan dari SQLite dan sisipkan identitas sistem AERA di urutan pertama
    let messages = build_request_messages(&app_state.database, &conversation_id)?;

    // 2. Ambil konfigurasi routing dari SQLite
    let saved_config = settings::get(&app_state.database, "ai.routing")?
        .ok_or_else(|| "AI routing configuration belum disimpan".to_string())?;

    // 3. Ubah JSON menjadi RoutingConfig
    let config: RoutingConfig = serde_json::from_str(&saved_config)
        .map_err(|error| format!("Invalid routing configuration: {error}"))?;

    config.validate()?;

    // 4. Tentukan model berdasarkan mode Quick, Conversation, atau Deep
    let route = config.get_route(mode).clone();

    // 5. Ambil API key dari Keychain
    let api_key = security::get_api_key("tokenmurah")?
        .ok_or_else(|| "TokenMurah API key belum tersimpan".to_string())?;

    // 6. Buat provider dan daftarkan ke registry
    match route.provider.as_str() {
        "tokenmurah" => {
            let provider = Arc::new(create_tokenmurah_provider(api_key));

            let mut registry = ProviderRegistry::new();

            registry.register("tokenmurah".to_string(), provider);

            // 7. Ambil provider utama dari registry
            let primary_provider = registry
                .get(&route.provider)
                .map_err(|error| error.to_string())?;

            // 8. Siapkan request untuk model utama dengan system identity + riwayat lengkap
            let primary_request = build_ai_request(messages.clone(), route.model);

            // 9. Siapkan fallback jika dikonfigurasi
            let fallback = match (route.fallback_provider, route.fallback_model) {
                (Some(provider_id), Some(model)) => {
                    let fallback_provider = registry
                        .get(&provider_id)
                        .map_err(|error| error.to_string())?;

                    let fallback_request = build_ai_request(messages, model);

                    Some((fallback_provider, fallback_request))
                }

                (None, None) => None,

                // Konfigurasi tidak lengkap
                _ => {
                    return Err("Konfigurasi fallback tidak lengkap".to_string());
                }
            };

            // 9. Jalankan Gateway dengan mekanisme fallback
            gateway
                .generate_with_fallback(
                    primary_provider.as_ref(),
                    fallback
                        .as_ref()
                        .map(|(provider, request)| (provider.as_ref(), request.clone())),
                    primary_request,
                )
                .await
                .map_err(|error| format!("AI request failed: {error:?}"))
        }

        unsupported => Err(format!(
            "Provider '{}' belum didukung oleh AI Gateway",
            unsupported
        )),
    }
}

// Menyimpan status pembatalan untuk stream AI yang sedang berjalan
pub struct StreamRegistry {
    active: Mutex<HashMap<String, StreamCancelToken>>,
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

    fn cancel(&self, stream_id: &str) -> bool {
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
    conversation_id: String,
    mode: AIResponseMode,
    on_event: Channel<StreamEvent>,
    app_state: State<'_, AppState>,
    stream_registry: State<'_, Arc<StreamRegistry>>,
) -> Result<AIResponse, String> {
    let messages = build_request_messages(&app_state.database, &conversation_id)?;

    let saved_config = settings::get(&app_state.database, "ai.routing")?.ok_or_else(|| {
        "AI routing configuration has not been saved yet. Configure Model Routing in Settings."
            .to_string()
    })?;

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
    let (_stream_guard, cancel_token) =
        StreamRegistrationGuard::register(&stream_registry, &stream_id);

    let primary_request = build_ai_request(messages.clone(), route.model);
    let fallback = match (route.fallback_provider.as_deref(), route.fallback_model) {
        (Some("tokenmurah"), Some(fallback_model)) => Some((
            &provider as &dyn StreamProvider,
            build_ai_request(messages, fallback_model),
        )),
        _ => None,
    };

    let final_result = gateway::execute_stream_with_fallback(
        &provider,
        fallback,
        primary_request,
        &cancel_token,
        |delta| {
            let _ = on_event.send(StreamEvent::Chunk {
                delta: delta.to_string(),
            });
        },
    )
    .await;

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
