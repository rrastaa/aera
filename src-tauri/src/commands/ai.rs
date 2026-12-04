
use std::sync::Arc;
use tauri::State;
use crate::ai::providers::mock::MockProvider;

use crate::ai::{
    gateway::AIGateway,
    providers::{
        AIRequest, AIResponse, AIResponseMode, ProviderRegistry,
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
                message: message.clone(),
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
                        message: message.clone(),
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
            message,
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
