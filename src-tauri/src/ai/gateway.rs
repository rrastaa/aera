use super::error::AIError;
use super::providers::{
    AIProvider, AIRequest, AIResponse, ProviderRegistry, StreamCancelToken, StreamProvider,
};

pub struct AIGateway;

impl AIGateway {
    pub fn new() -> Self {
        Self
    }

    // Mengirim request ke provider utama
    pub async fn generate_with_provider(
        &self,
        provider: &dyn AIProvider,
        request: AIRequest,
    ) -> Result<AIResponse, AIError> {
        let provider_name = provider.name().to_string();

        let mut response = provider.generate(request).await?;
        response.provider = provider_name;

        Ok(response)
    }

    // Mengirim request dan mencoba fallback jika error bisa diulang
    pub async fn generate_with_fallback(
        &self,
        primary: &dyn AIProvider,
        fallback: Option<(&dyn AIProvider, AIRequest)>,
        primary_request: AIRequest,
    ) -> Result<AIResponse, AIError> {
        match self.generate_with_provider(primary, primary_request).await {
            Ok(response) => Ok(response),

            Err(primary_error) => {
                // Error non-teknis tidak perlu mencoba fallback
                if !primary_error.is_retryable() {
                    return Err(primary_error);
                }

                // Jika fallback tidak tersedia, kembalikan error utama
                let Some((fallback_provider, fallback_request)) = fallback else {
                    return Err(primary_error);
                };

                // Maksimal satu kali percobaan fallback
                self.generate_with_provider(fallback_provider, fallback_request)
                    .await
            }
        }
    }

    // Mengambil provider dari registry berdasarkan ID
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

// Menjalankan streaming pada primary provider dengan maksimal satu fallback jika gagal sebelum chunk pertama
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
            response.provider = primary.name().to_string();
            Ok(response)
        }
        Err(primary_error) => {
            if cancel_token.is_cancelled() || matches!(primary_error, AIError::Cancelled) {
                return Err(AIError::Cancelled);
            }

            // Hanya jalankan fallback jika error retryable, belum ada chunk yang terkirim, dan tidak dibatalkan
            if !emitted_any_chunk && primary_error.is_retryable() {
                let Some((fallback_provider, fallback_request)) = fallback else {
                    return Err(primary_error);
                };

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
                fallback_response.provider = fallback_provider.name().to_string();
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
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    // Membuat runtime untuk menjalankan async test
    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
    }

    // Membuat request sederhana untuk pengujian
    fn request() -> AIRequest {
        AIRequest {
            messages: vec![AIMessage {
                role: "user".to_string(),
                content: "Hello Aera".to_string(),
            }],
            model: "mock-model".to_string(),
        }
    }

    // Memastikan gateway bisa menggunakan provider dari registry
    #[test]
    fn generates_response_from_registry() {
        let mut registry = ProviderRegistry::new();

        registry.register("mock".to_string(), Arc::new(MockProvider::success()));

        let gateway = AIGateway::new();
        let result =
            runtime().block_on(gateway.generate_from_registry(&registry, "mock", request()));

        assert!(result.is_ok());
        assert!(result.unwrap().content.contains("Hello Aera"));
    }

    // Memastikan provider yang tidak terdaftar menghasilkan error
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

    // Fallback digunakan ketika provider utama mengalami error teknis
    #[test]
    fn uses_fallback_when_primary_has_retryable_error() {
        let primary = MockProvider::failure(AIError::Network);
        let fallback = MockProvider::success();
        let gateway = AIGateway::new();

        let result = runtime().block_on(gateway.generate_with_fallback(
            &primary,
            Some((&fallback, request())),
            request(),
        ));

        assert!(result.is_ok());
        assert_eq!(result.unwrap().provider, "Mock Provider");
    }

    // Error autentikasi tidak boleh memicu fallback
    #[test]
    fn does_not_use_fallback_for_non_retryable_error() {
        let primary = MockProvider::failure(AIError::Authentication);
        let fallback = MockProvider::success();
        let gateway = AIGateway::new();

        let result = runtime().block_on(gateway.generate_with_fallback(
            &primary,
            Some((&fallback, request())),
            request(),
        ));

        assert_eq!(result.unwrap_err(), AIError::Authentication);
    }

    // Error utama dikembalikan jika fallback tidak tersedia
    #[test]
    fn returns_primary_error_when_fallback_is_unavailable() {
        let primary = MockProvider::failure(AIError::Network);
        let gateway = AIGateway::new();

        let result = runtime().block_on(gateway.generate_with_fallback(&primary, None, request()));

        assert_eq!(result.unwrap_err(), AIError::Network);
    }

    // Mock provider streaming khusus pengujian tanpa jaringan atau API key
    struct MockStreamProvider {
        provider_name: &'static str,
        chunks: Vec<&'static str>,
        error: Option<AIError>,
        call_count: Arc<AtomicUsize>,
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
            }
        }

        fn calls(&self) -> usize {
            self.call_count.load(Ordering::SeqCst)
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

                Ok(AIResponse {
                    content: full_content,
                    model: request.model,
                    provider: self.provider_name.to_string(),
                })
            })
        }
    }

    // Mock provider yang menunggu selamanya sampai StreamCancelToken dibatalkan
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

    // Fallback berjalan ketika primary gagal HTTP 502 sebelum mengirim chunk pertama
    #[test]
    fn fallback_runs_when_primary_fails_with_502_before_first_chunk() {
        let primary =
            MockStreamProvider::new("Primary", vec![], Some(AIError::Server { status: 502 }));
        let fallback = MockStreamProvider::new("Fallback", vec!["Hello ", "world"], None);
        let cancel_token = StreamCancelToken::new();
        let mut received = Vec::new();

        let result = runtime().block_on(execute_stream_with_fallback(
            &primary,
            Some((&fallback, request())),
            request(),
            &cancel_token,
            |delta| received.push(delta.to_string()),
        ));

        let response = result.expect("fallback should succeed");
        assert_eq!(response.content, "Hello world");
        assert_eq!(response.provider, "Fallback");
        assert_eq!(received, vec!["Hello ", "world"]);
        assert_eq!(primary.calls(), 1);
        assert_eq!(fallback.calls(), 1);
    }

    // Fallback berjalan ketika primary gagal Network atau Timeout sebelum mengirim chunk pertama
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

    // Fallback tidak dijalankan jika primary sudah mengirim chunk sebelum gagal HTTP 502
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

    // Fallback tidak dijalankan untuk error non-retryable (misalnya HTTP 400 / Authentication)
    #[test]
    fn fallback_skipped_on_non_retryable_error() {
        let primary = MockStreamProvider::new(
            "Primary",
            vec![],
            Some(AIError::InvalidRequest { status: 400 }),
        );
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

        assert_eq!(result.unwrap_err(), AIError::InvalidRequest { status: 400 });
        assert!(received.is_empty());
        assert_eq!(primary.calls(), 1);
        assert_eq!(fallback.calls(), 0);
    }

    // Fallback tidak dijalankan jika stream dibatalkan oleh pengguna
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

    // Pembatalan saat stream sedang menunggu chunk harus berhenti responsif tanpa memicu fallback
    #[test]
    fn cancellation_aborts_pending_stream_while_waiting_for_chunk() {
        let primary = PendingStreamProvider::new();
        let fallback = MockStreamProvider::new("Fallback", vec!["ok"], None);
        let cancel_token = StreamCancelToken::new();
        let token_to_cancel = cancel_token.clone();

        let mut received = Vec::new();
        let result = runtime().block_on(async {
            let stream_fut = execute_stream_with_fallback(
                &primary,
                Some((&fallback, request())),
                request(),
                &cancel_token,
                |delta| received.push(delta.to_string()),
            );

            let cancel_fut = async move {
                tokio::task::yield_now().await;
                token_to_cancel.cancel();
            };

            let mut stream_fut = std::pin::pin!(stream_fut);
            let mut cancel_fut = std::pin::pin!(cancel_fut);
            let mut cancel_done = false;

            std::future::poll_fn(|cx| {
                if !cancel_done && cancel_fut.as_mut().poll(cx).is_ready() {
                    cancel_done = true;
                }
                stream_fut.as_mut().poll(cx)
            })
            .await
        });

        assert_eq!(result.unwrap_err(), AIError::Cancelled);
        assert!(received.is_empty());
        assert_eq!(primary.call_count.load(Ordering::SeqCst), 1);
        assert_eq!(fallback.calls(), 0);
    }

    // Pembatalan setelah menerima chunk pertama harus menghentikan stream tanpa menjalankan fallback
    #[test]
    fn cancellation_after_first_chunk_stops_stream_without_fallback() {
        let primary = MockStreamProvider::new("Primary", vec!["chunk-1", "chunk-2"], None);
        let fallback = MockStreamProvider::new("Fallback", vec!["ok"], None);
        let cancel_token = StreamCancelToken::new();
        let token_in_cb = cancel_token.clone();
        let mut received = Vec::new();

        let result = runtime().block_on(execute_stream_with_fallback(
            &primary,
            Some((&fallback, request())),
            request(),
            &cancel_token,
            |delta| {
                received.push(delta.to_string());
                token_in_cb.cancel();
            },
        ));

        assert_eq!(result.unwrap_err(), AIError::Cancelled);
        assert_eq!(received, vec!["chunk-1"]);
        assert_eq!(primary.calls(), 1);
        assert_eq!(fallback.calls(), 0);
    }
}
