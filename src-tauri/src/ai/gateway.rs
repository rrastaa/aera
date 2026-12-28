use std::sync::Arc;

use crate::database::repositories::provider_variant::ProviderVariantRecord;
use crate::security::CredentialStore;

use super::error::AIError;
use super::providers::{
    AIProvider, AIRequest, AIResponse, FallbackMetadata, PROVIDER_CUSTOM, PROVIDER_GEMINI,
    PROVIDER_OPENAI, PROVIDER_TOKENMURAH, ProviderCapabilities, ProviderRegistry, RegisteredVariant,
    StreamCancelToken, StreamProvider,
    adapters::{
        ProviderConfig, build_shared_http_client,
        gemini::{GEMINI_DEFAULT_BASE_URL, GeminiProvider},
        openai::{OPENAI_DEFAULT_BASE_URL, OpenAIProvider},
        tokenmurah::TokenMurahProvider,
    },
};

pub const TOKENMURAH_DEFAULT_BASE_URL: &str = "https://tokenmurah.net/v1";

/// Mengonversi AIError ke kode alasan teknis yang aman (tanpa pernah membocorkan kredensial/header).
pub fn safe_fallback_reason(error: &AIError) -> String {
    match error {
        AIError::Timeout => "timeout".to_string(),
        AIError::RateLimited => "rate_limited".to_string(),
        AIError::Network => "network_error".to_string(),
        AIError::Server { status } => format!("server_error_{status}"),
        AIError::Authentication => "authentication_error".to_string(),
        AIError::InvalidRequest { status } => format!("invalid_request_{status}"),
        AIError::Cancelled => "cancelled".to_string(),
        AIError::Unknown(_) => "provider_error".to_string(),
    }
}

/// Membangun satu `ProviderRegistry` terpusat dengan SATU adapter induk per provider
/// (`TokenMurahProvider`, `OpenAIProvider`, `GeminiProvider`) dan mendaftarkan seluruh varian
/// dari SQLite + status kredensialnya tanpa menggandakan adapter atau membocorkan API key.
pub fn build_centralized_registry_with_variants(
    client: &reqwest::Client,
    variants: &[ProviderVariantRecord],
    credentials: &dyn CredentialStore,
) -> Result<ProviderRegistry, String> {
    let mut registry = ProviderRegistry::new();

    registry.register_shared_adapter(
        PROVIDER_TOKENMURAH,
        "TokenMurah",
        ProviderCapabilities::full(),
        Arc::new(TokenMurahProvider::with_client(
            client.clone(),
            ProviderConfig::shared(TOKENMURAH_DEFAULT_BASE_URL),
        )),
    )?;

    registry.register_shared_adapter(
        PROVIDER_OPENAI,
        "OpenAI Direct",
        OpenAIProvider::capabilities(),
        Arc::new(OpenAIProvider::with_client(
            client.clone(),
            ProviderConfig::shared(OPENAI_DEFAULT_BASE_URL),
        )),
    )?;

    registry.register_shared_adapter(
        PROVIDER_GEMINI,
        "Google Gemini",
        GeminiProvider::capabilities(),
        Arc::new(GeminiProvider::with_client(
            client.clone(),
            ProviderConfig::shared(GEMINI_DEFAULT_BASE_URL),
        )),
    )?;

    registry.register_shared_adapter(
        PROVIDER_CUSTOM,
        "Custom (OpenAI-Compatible)",
        ProviderCapabilities::full(),
        Arc::new(TokenMurahProvider::with_client(
            client.clone(),
            ProviderConfig::shared(TOKENMURAH_DEFAULT_BASE_URL),
        )),
    )?;

    for variant in variants {
        let configured = credentials.has_variant(&variant.id).unwrap_or(false);
        registry.register_variant(RegisteredVariant {
            id: variant.id.clone(),
            provider_id: variant.provider_id.clone(),
            name: variant.name.clone(),
            base_url: variant.base_url.clone(),
            enabled: variant.enabled,
            configured,
        })?;
    }

    Ok(registry)
}

/// Membangun satu `ProviderRegistry` terpusat untuk `tokenmurah`, `openai`, dan `gemini`
/// menggunakan satu `reqwest::Client` bersama dan `CredentialStore` aktif.
#[allow(dead_code)]
pub fn build_centralized_registry(
    client: &reqwest::Client,
    credentials: &dyn CredentialStore,
) -> Result<ProviderRegistry, String> {
    let mut registry = ProviderRegistry::new();

    // 1. TokenMurah
    if let Some(key) = credentials.get(PROVIDER_TOKENMURAH)? {
        let provider = Arc::new(TokenMurahProvider::with_client(
            client.clone(),
            ProviderConfig::new(TOKENMURAH_DEFAULT_BASE_URL, key),
        ));
        registry.register_streaming(
            PROVIDER_TOKENMURAH,
            "TokenMurah",
            ProviderCapabilities::full(),
            provider,
        )?;
    } else {
        registry.register_unconfigured(
            PROVIDER_TOKENMURAH,
            "TokenMurah",
            ProviderCapabilities::full(),
        )?;
    }

    // 2. OpenAI Direct
    if let Some(key) = credentials.get(PROVIDER_OPENAI)? {
        let provider = Arc::new(OpenAIProvider::with_client(
            client.clone(),
            ProviderConfig::new(OPENAI_DEFAULT_BASE_URL, key),
        ));
        registry.register_streaming(
            PROVIDER_OPENAI,
            "OpenAI Direct",
            OpenAIProvider::capabilities(),
            provider,
        )?;
    } else {
        registry.register_unconfigured(
            PROVIDER_OPENAI,
            "OpenAI Direct",
            OpenAIProvider::capabilities(),
        )?;
    }

    // 3. Google Gemini Direct
    if let Some(key) = credentials.get(PROVIDER_GEMINI)? {
        let provider = Arc::new(GeminiProvider::with_client(
            client.clone(),
            ProviderConfig::new(GEMINI_DEFAULT_BASE_URL, key),
        ));
        registry.register_streaming(
            PROVIDER_GEMINI,
            "Google Gemini",
            GeminiProvider::capabilities(),
            provider,
        )?;
    } else {
        registry.register_unconfigured(
            PROVIDER_GEMINI,
            "Google Gemini",
            GeminiProvider::capabilities(),
        )?;
    }

    Ok(registry)
}

pub struct AIGateway {
    http_client: reqwest::Client,
}

impl Default for AIGateway {
    fn default() -> Self {
        Self::new()
    }
}

impl AIGateway {
    pub fn new() -> Self {
        Self {
            http_client: build_shared_http_client(),
        }
    }

    pub fn http_client(&self) -> &reqwest::Client {
        &self.http_client
    }

    // Mengirim request ke provider tunggal
    pub async fn generate_with_provider(
        &self,
        provider: &dyn AIProvider,
        request: AIRequest,
    ) -> Result<AIResponse, AIError> {
        let provider_name = provider.name().to_string();
        let variant_id = provider.variant_id().map(str::to_string);
        let variant_name = provider.variant_name().map(str::to_string);
        let mut response = provider.generate(request).await?;
        response.provider = provider_name;
        if variant_id.is_some() {
            response.variant_id = variant_id;
            response.variant_name = variant_name;
        }
        Ok(response)
    }

    // Mengirim request dengan maksimal satu percobaan fallback lintas-provider/varian untuk error teknis retryable,
    // serta menyematkan FallbackMetadata yang aman (bebas rahasia) pada AIResponse.
    pub async fn generate_with_fallback(
        &self,
        primary: &dyn AIProvider,
        fallback: Option<(&dyn AIProvider, AIRequest)>,
        primary_request: AIRequest,
    ) -> Result<AIResponse, AIError> {
        let primary_provider_name = primary.name().to_string();
        let primary_variant_id = primary.variant_id().map(str::to_string);
        let primary_model_id = primary_request.model.clone();
        let configured_fb_meta = fallback.as_ref().map(|(fb_prov, fb_req)| {
            (
                fb_prov.name().to_string(),
                fb_prov.variant_id().map(str::to_string),
                fb_req.model.clone(),
            )
        });

        match self.generate_with_provider(primary, primary_request).await {
            Ok(mut response) => {
                response.fallback = Some(FallbackMetadata {
                    primary_provider: primary_provider_name,
                    primary_variant_id,
                    primary_model: primary_model_id,
                    fallback_provider: configured_fb_meta.as_ref().map(|(p, _, _)| p.clone()),
                    fallback_variant_id: configured_fb_meta
                        .as_ref()
                        .and_then(|(_, v, _)| v.clone()),
                    fallback_model: configured_fb_meta.as_ref().map(|(_, _, m)| m.clone()),
                    fallback_used: false,
                    fallback_reason: None,
                    final_outcome: "primary_succeeded".to_string(),
                });
                Ok(response)
            }

            Err(primary_error) => {
                if !primary_error.is_retryable() {
                    return Err(primary_error);
                }

                let Some((fallback_provider, fallback_request)) = fallback else {
                    return Err(primary_error);
                };

                let reason = safe_fallback_reason(&primary_error);
                let fb_provider_name = fallback_provider.name().to_string();
                let fb_variant_id = fallback_provider.variant_id().map(str::to_string);
                let fb_model_id = fallback_request.model.clone();

                // Maksimal tepat 1 kali percobaan fallback (tidak pernah loop tak terbatas)
                let mut fb_response = self
                    .generate_with_provider(fallback_provider, fallback_request)
                    .await?;

                fb_response.fallback = Some(FallbackMetadata {
                    primary_provider: primary_provider_name,
                    primary_variant_id,
                    primary_model: primary_model_id,
                    fallback_provider: Some(fb_provider_name),
                    fallback_variant_id: fb_variant_id,
                    fallback_model: Some(fb_model_id),
                    fallback_used: true,
                    fallback_reason: Some(reason),
                    final_outcome: "fallback_succeeded".to_string(),
                });

                Ok(fb_response)
            }
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub async fn generate_from_registry(
        &self,
        registry: &ProviderRegistry,
        provider_id: &str,
        request: AIRequest,
    ) -> Result<AIResponse, AIError> {
        let provider = registry.get(provider_id).map_err(AIError::Unknown)?;
        self.generate_with_provider(provider.as_ref(), request)
            .await
    }
}

/// Menjalankan streaming pada primary provider dengan maksimal satu fallback lintas-provider
/// HANYA jika gagal dengan error teknis retryable sebelum chunk pertama terkirim dan belum dibatalkan.
pub async fn execute_stream_with_fallback<F>(
    primary: &dyn StreamProvider,
    fallback: Option<(&dyn StreamProvider, AIRequest)>,
    primary_request: AIRequest,
    cancel_token: &StreamCancelToken,
    mut on_delta: F,
) -> Result<AIResponse, AIError>
where
    F: FnMut(&str) + Send,
{
    if cancel_token.is_cancelled() {
        return Err(AIError::Cancelled);
    }

    let primary_provider_name = primary.name().to_string();
    let primary_variant_id = primary.variant_id().map(str::to_string);
    let primary_variant_name = primary.variant_name().map(str::to_string);
    let primary_model_id = primary_request.model.clone();
    let configured_fb_meta = fallback.as_ref().map(|(fb_prov, fb_req)| {
        (
            fb_prov.name().to_string(),
            fb_prov.variant_id().map(str::to_string),
            fb_req.model.clone(),
        )
    });

    let mut emitted_any_chunk = false;

    let primary_result = {
        let mut handle_chunk = |delta: &str| {
            if cancel_token.is_cancelled() {
                return false;
            }
            emitted_any_chunk = true;
            on_delta(delta);
            true
        };

        primary
            .stream_generate(primary_request, cancel_token, &mut handle_chunk)
            .await
    };

    match primary_result {
        Ok(mut response) => {
            response.provider = primary_provider_name.clone();
            if primary_variant_id.is_some() {
                response.variant_id = primary_variant_id.clone();
                response.variant_name = primary_variant_name;
            }
            response.fallback = Some(FallbackMetadata {
                primary_provider: primary_provider_name,
                primary_variant_id,
                primary_model: primary_model_id,
                fallback_provider: configured_fb_meta.as_ref().map(|(p, _, _)| p.clone()),
                fallback_variant_id: configured_fb_meta.as_ref().and_then(|(_, v, _)| v.clone()),
                fallback_model: configured_fb_meta.as_ref().map(|(_, _, m)| m.clone()),
                fallback_used: false,
                fallback_reason: None,
                final_outcome: "primary_succeeded".to_string(),
            });
            Ok(response)
        }
        Err(primary_error) => {
            if cancel_token.is_cancelled() || matches!(primary_error, AIError::Cancelled) {
                return Err(AIError::Cancelled);
            }

            if !emitted_any_chunk && primary_error.is_retryable() {
                let Some((fallback_provider, fallback_request)) = fallback else {
                    return Err(primary_error);
                };

                let reason = safe_fallback_reason(&primary_error);
                let fb_provider_name = fallback_provider.name().to_string();
                let fb_variant_id = fallback_provider.variant_id().map(str::to_string);
                let fb_variant_name = fallback_provider.variant_name().map(str::to_string);
                let fb_model_id = fallback_request.model.clone();

                let mut handle_fallback_chunk = |delta: &str| {
                    if cancel_token.is_cancelled() {
                        return false;
                    }
                    on_delta(delta);
                    true
                };

                let mut fallback_response = fallback_provider
                    .stream_generate(fallback_request, cancel_token, &mut handle_fallback_chunk)
                    .await?;
                fallback_response.provider = fb_provider_name.clone();
                if fb_variant_id.is_some() {
                    fallback_response.variant_id = fb_variant_id.clone();
                    fallback_response.variant_name = fb_variant_name;
                }
                fallback_response.fallback = Some(FallbackMetadata {
                    primary_provider: primary_provider_name,
                    primary_variant_id,
                    primary_model: primary_model_id,
                    fallback_provider: Some(fb_provider_name),
                    fallback_variant_id: fb_variant_id,
                    fallback_model: Some(fb_model_id),
                    fallback_used: true,
                    fallback_reason: Some(reason),
                    final_outcome: "fallback_succeeded".to_string(),
                });
                Ok(fallback_response)
            } else {
                Err(primary_error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::providers::{AIMessage, await_or_cancel, mock::MockProvider};
    use crate::security::InMemoryCredentialStore;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
    }

    fn request_for(model: &str) -> AIRequest {
        AIRequest::new(
            vec![
                AIMessage {
                    role: "system".to_string(),
                    content: "System identity + preferences + memory".to_string(),
                },
                AIMessage {
                    role: "user".to_string(),
                    content: "Hello Aera".to_string(),
                },
            ],
            model,
        )
    }

    fn request() -> AIRequest {
        request_for("mock-model")
    }

    #[test]
    fn builds_centralized_registry_with_configured_and_unconfigured_providers() {
        let store = InMemoryCredentialStore::new();
        store.save("openai", "sk-secret").unwrap();
        store.save("gemini", "gem-secret").unwrap();

        let gateway = AIGateway::new();
        let registry = build_centralized_registry(gateway.http_client(), &store).unwrap();

        assert!(!registry.is_available("tokenmurah"));
        assert!(registry.is_available("openai"));
        assert!(registry.is_available("gemini"));
        assert!(registry.get_stream("openai").is_ok());
        assert!(registry.get_stream("gemini").is_ok());
        assert!(registry.get_stream("tokenmurah").is_err());
    }

    #[test]
    fn generates_response_from_registry() {
        let mut registry = ProviderRegistry::new();
        registry
            .register("mock", Arc::new(MockProvider::success()))
            .unwrap();

        let gateway = AIGateway::new();
        let result =
            runtime().block_on(gateway.generate_from_registry(&registry, "mock", request()));

        assert!(result.is_ok());
        assert!(result.unwrap().content.contains("Hello Aera"));
    }

    #[test]
    fn returns_error_for_unknown_provider() {
        let registry = ProviderRegistry::new();
        let gateway = AIGateway::new();

        let result =
            runtime().block_on(gateway.generate_from_registry(&registry, "unknown", request()));

        assert_eq!(
            result.unwrap_err(),
            AIError::Unknown("Provider 'unknown' tidak ditemukan".to_string())
        );
    }

    #[test]
    fn uses_fallback_and_records_safe_metadata_when_primary_has_retryable_error() {
        let primary = MockProvider::failure(AIError::RateLimited);
        let fallback = MockProvider::success();
        let gateway = AIGateway::new();

        let resp = runtime()
            .block_on(gateway.generate_with_fallback(
                &primary,
                Some((&fallback, request_for("gemini-3.8-flash"))),
                request_for("gpt-6-luna"),
            ))
            .expect("fallback should succeed");

        let meta = resp.fallback.expect("fallback metadata should be present");
        assert!(meta.fallback_used);
        assert_eq!(meta.primary_model, "gpt-6-luna");
        assert_eq!(meta.fallback_model.as_deref(), Some("gemini-3.8-flash"));
        assert_eq!(meta.fallback_reason.as_deref(), Some("rate_limited"));
        assert_eq!(meta.final_outcome, "fallback_succeeded");
    }

    #[test]
    fn does_not_use_fallback_for_non_retryable_errors_or_cancellation() {
        for err in [
            AIError::Authentication,
            AIError::InvalidRequest { status: 400 },
            AIError::Cancelled,
        ] {
            let primary = MockProvider::failure(err.clone());
            let fallback = MockProvider::success();
            let gateway = AIGateway::new();

            let result = runtime().block_on(gateway.generate_with_fallback(
                &primary,
                Some((&fallback, request())),
                request(),
            ));

            assert_eq!(result.unwrap_err(), err);
        }
    }

    #[test]
    fn returns_primary_error_when_fallback_is_unavailable_or_both_fail() {
        let primary = MockProvider::failure(AIError::Timeout);
        let gateway = AIGateway::new();
        let result = runtime().block_on(gateway.generate_with_fallback(&primary, None, request()));
        assert_eq!(result.unwrap_err(), AIError::Timeout);

        // Both primary and fallback fail: attempts fallback at most once and returns fallback error
        let failing_fb = MockProvider::failure(AIError::Server { status: 503 });
        let both_err = runtime().block_on(gateway.generate_with_fallback(
            &primary,
            Some((&failing_fb, request_for("fb-model"))),
            request_for("pri-model"),
        ));
        assert_eq!(both_err.unwrap_err(), AIError::Server { status: 503 });
    }

    struct MockStreamProvider {
        provider_name: &'static str,
        chunks: Vec<&'static str>,
        error: Option<AIError>,
        call_count: Arc<AtomicUsize>,
        captured_system_prompt: Arc<std::sync::Mutex<Option<String>>>,
    }

    impl MockStreamProvider {
        fn new(
            provider_name: &'static str,
            chunks: Vec<&'static str>,
            error: Option<AIError>,
        ) -> Self {
            Self {
                provider_name,
                chunks,
                error,
                call_count: Arc::new(AtomicUsize::new(0)),
                captured_system_prompt: Arc::new(std::sync::Mutex::new(None)),
            }
        }

        fn calls(&self) -> usize {
            self.call_count.load(Ordering::SeqCst)
        }

        fn captured_system(&self) -> Option<String> {
            self.captured_system_prompt.lock().unwrap().clone()
        }
    }

    impl StreamProvider for MockStreamProvider {
        fn name(&self) -> &str {
            self.provider_name
        }

        fn stream_generate<'a>(
            &'a self,
            request: AIRequest,
            cancel_token: &'a StreamCancelToken,
            on_chunk: &'a mut (dyn FnMut(&str) -> bool + Send),
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<AIResponse, AIError>> + Send + 'a>,
        > {
            Box::pin(async move {
                self.call_count.fetch_add(1, Ordering::SeqCst);
                if let Some(sys) = request.messages.iter().find(|m| m.role == "system") {
                    *self.captured_system_prompt.lock().unwrap() = Some(sys.content.clone());
                }

                if cancel_token.is_cancelled() {
                    return Err(AIError::Cancelled);
                }

                let mut full_content = String::new();
                for chunk in &self.chunks {
                    full_content.push_str(chunk);
                    if !on_chunk(chunk) || cancel_token.is_cancelled() {
                        return Err(AIError::Cancelled);
                    }
                }

                if let Some(err) = &self.error {
                    return Err(err.clone());
                }

                Ok(AIResponse::new(
                    full_content,
                    request.model,
                    self.provider_name.to_string(),
                ))
            })
        }
    }

    struct PendingStreamProvider {
        call_count: Arc<AtomicUsize>,
    }

    impl PendingStreamProvider {
        fn new() -> Self {
            Self {
                call_count: Arc::new(AtomicUsize::new(0)),
            }
        }
    }

    impl StreamProvider for PendingStreamProvider {
        fn name(&self) -> &str {
            "PendingPrimary"
        }

        fn stream_generate<'a>(
            &'a self,
            _request: AIRequest,
            cancel_token: &'a StreamCancelToken,
            _on_chunk: &'a mut (dyn FnMut(&str) -> bool + Send),
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<AIResponse, AIError>> + Send + 'a>,
        > {
            Box::pin(async move {
                self.call_count.fetch_add(1, Ordering::SeqCst);
                let _ = await_or_cancel(std::future::pending::<()>(), cancel_token).await;
                Err(AIError::Cancelled)
            })
        }
    }

    #[test]
    fn fallback_runs_when_primary_fails_with_502_before_first_chunk_and_preserves_context() {
        let primary = MockStreamProvider::new(
            "OpenAI Direct",
            vec![],
            Some(AIError::Server { status: 502 }),
        );
        let fallback = MockStreamProvider::new("Google Gemini", vec!["Hello ", "world"], None);
        let cancel_token = StreamCancelToken::new();
        let mut received = Vec::new();

        let result = runtime().block_on(execute_stream_with_fallback(
            &primary,
            Some((&fallback, request_for("gemini-3.5-flash-lite"))),
            request_for("gpt-6-luna"),
            &cancel_token,
            |delta| received.push(delta.to_string()),
        ));

        let response = result.expect("fallback should succeed");
        assert_eq!(response.content, "Hello world");
        assert_eq!(response.provider, "Google Gemini");
        assert_eq!(received, vec!["Hello ", "world"]);
        assert_eq!(primary.calls(), 1);
        assert_eq!(fallback.calls(), 1);
        // Preserves full system identity + preferences + memory across fallback
        assert_eq!(
            fallback.captured_system().as_deref(),
            Some("System identity + preferences + memory")
        );

        let meta = response.fallback.unwrap();
        assert!(meta.fallback_used);
        assert_eq!(meta.primary_provider, "OpenAI Direct");
        assert_eq!(meta.primary_model, "gpt-6-luna");
        assert_eq!(meta.fallback_provider.as_deref(), Some("Google Gemini"));
        assert_eq!(
            meta.fallback_model.as_deref(),
            Some("gemini-3.5-flash-lite")
        );
        assert_eq!(meta.fallback_reason.as_deref(), Some("server_error_502"));
        assert_eq!(meta.final_outcome, "fallback_succeeded");
    }

    #[test]
    fn fallback_runs_on_network_or_timeout_before_first_chunk() {
        for retryable_err in [AIError::Network, AIError::Timeout] {
            let primary = MockStreamProvider::new("Primary", vec![], Some(retryable_err));
            let fallback = MockStreamProvider::new("Fallback", vec!["recovered"], None);
            let cancel_token = StreamCancelToken::new();
            let mut received = Vec::new();

            let result = runtime().block_on(execute_stream_with_fallback(
                &primary,
                Some((&fallback, request())),
                request(),
                &cancel_token,
                |delta| received.push(delta.to_string()),
            ));

            let response = result.expect("fallback should recover from network/timeout");
            assert_eq!(response.content, "recovered");
            assert_eq!(response.provider, "Fallback");
            assert_eq!(primary.calls(), 1);
            assert_eq!(fallback.calls(), 1);
        }
    }

    #[test]
    fn fallback_skipped_when_primary_fails_with_502_after_emitting_chunk() {
        let primary = MockStreamProvider::new(
            "Primary",
            vec!["partial"],
            Some(AIError::Server { status: 502 }),
        );
        let fallback = MockStreamProvider::new("Fallback", vec!["should-not-run"], None);
        let cancel_token = StreamCancelToken::new();
        let mut received = Vec::new();

        let result = runtime().block_on(execute_stream_with_fallback(
            &primary,
            Some((&fallback, request())),
            request(),
            &cancel_token,
            |delta| received.push(delta.to_string()),
        ));

        assert_eq!(result.unwrap_err(), AIError::Server { status: 502 });
        assert_eq!(received, vec!["partial"]);
        assert_eq!(primary.calls(), 1);
        assert_eq!(fallback.calls(), 0);
    }

    #[test]
    fn fallback_skipped_on_non_retryable_error() {
        for non_retryable in [
            AIError::Authentication,
            AIError::InvalidRequest { status: 400 },
        ] {
            let primary = MockStreamProvider::new("Primary", vec![], Some(non_retryable.clone()));
            let fallback = MockStreamProvider::new("Fallback", vec!["ok"], None);
            let cancel_token = StreamCancelToken::new();
            let mut received = Vec::new();

            let result = runtime().block_on(execute_stream_with_fallback(
                &primary,
                Some((&fallback, request())),
                request(),
                &cancel_token,
                |delta| received.push(delta.to_string()),
            ));

            assert_eq!(result.unwrap_err(), non_retryable);
            assert!(received.is_empty());
            assert_eq!(primary.calls(), 1);
            assert_eq!(fallback.calls(), 0);
        }
    }

    #[test]
    fn fallback_skipped_when_stream_is_cancelled() {
        let primary =
            MockStreamProvider::new("Primary", vec![], Some(AIError::Server { status: 502 }));
        let fallback = MockStreamProvider::new("Fallback", vec!["ok"], None);
        let cancel_token = StreamCancelToken::new();
        cancel_token.cancel();
        let mut received = Vec::new();

        let result = runtime().block_on(execute_stream_with_fallback(
            &primary,
            Some((&fallback, request())),
            request(),
            &cancel_token,
            |delta| received.push(delta.to_string()),
        ));

        assert_eq!(result.unwrap_err(), AIError::Cancelled);
        assert!(received.is_empty());
        assert_eq!(primary.calls(), 0);
        assert_eq!(fallback.calls(), 0);
    }

    #[test]
    fn cancellation_aborts_pending_stream_while_waiting_for_chunk() {
        let primary = PendingStreamProvider::new();
        let fallback = MockStreamProvider::new("Fallback", vec!["ok"], None);
        let cancel_token = StreamCancelToken::new();
        let cancel_clone = cancel_token.clone();

        let result = runtime().block_on(async {
            let cancel_handle = tokio::spawn(async move {
                tokio::task::yield_now().await;
                cancel_clone.cancel();
            });

            let res = execute_stream_with_fallback(
                &primary,
                Some((&fallback, request())),
                request(),
                &cancel_token,
                |_| {},
            )
            .await;

            let _ = cancel_handle.await;
            res
        });

        assert_eq!(result.unwrap_err(), AIError::Cancelled);
        assert_eq!(primary.call_count.load(Ordering::SeqCst), 1);
        assert_eq!(fallback.calls(), 0);
    }

    #[test]
    fn cancellation_after_first_chunk_stops_stream_without_fallback() {
        let primary = MockStreamProvider::new("Primary", vec!["first ", "second"], None);
        let fallback = MockStreamProvider::new("Fallback", vec!["ok"], None);
        let cancel_token = StreamCancelToken::new();
        let cancel_clone = cancel_token.clone();
        let mut received = Vec::new();

        let result = runtime().block_on(execute_stream_with_fallback(
            &primary,
            Some((&fallback, request())),
            request(),
            &cancel_token,
            |delta| {
                received.push(delta.to_string());
                cancel_clone.cancel();
            },
        ));

        assert_eq!(result.unwrap_err(), AIError::Cancelled);
        assert_eq!(received, vec!["first "]);
        assert_eq!(primary.calls(), 1);
        assert_eq!(fallback.calls(), 0);
    }
}
