
use super::error::AIError;
use super::providers::{
    AIProvider,
    AIRequest,
    AIResponse,
    ProviderRegistry,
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
                self.generate_with_provider(
                    fallback_provider,
                    fallback_request,
                ).await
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
        let provider = registry
            .get(provider_id)
            .map_err(AIError::Unknown)?;

        self.generate_with_provider(
            provider.as_ref(),
            request,
        ).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::providers::{AIMessage, mock::MockProvider};
    use std::sync::Arc;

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

        registry.register(
            "mock".to_string(),
            Arc::new(MockProvider::success()),
        );

        let gateway = AIGateway::new();
        let result = runtime().block_on(
            gateway.generate_from_registry(
                &registry,
                "mock",
                request(),
            ),
        );

        assert!(result.is_ok());
        assert!(result.unwrap().content.contains("Hello Aera"));
    }

    // Memastikan provider yang tidak terdaftar menghasilkan error
    #[test]
    fn returns_error_for_unknown_provider() {
        let registry = ProviderRegistry::new();
        let gateway = AIGateway::new();

        let result = runtime().block_on(
            gateway.generate_from_registry(
                &registry,
                "unknown",
                request(),
            ),
        );

        assert_eq!(
            result.unwrap_err(),
            AIError::Unknown(
                "Provider 'unknown' tidak ditemukan".to_string()
            )
        );
    }

    // Fallback digunakan ketika provider utama mengalami error teknis
    #[test]
    fn uses_fallback_when_primary_has_retryable_error() {
        let primary = MockProvider::failure(AIError::Network);
        let fallback = MockProvider::success();
        let gateway = AIGateway::new();

        let result = runtime().block_on(
            gateway.generate_with_fallback(
                &primary,
                Some((&fallback, request())),
                request(),
            ),
        );

        assert!(result.is_ok());
        assert_eq!(result.unwrap().provider, "Mock Provider");
    }

    // Error autentikasi tidak boleh memicu fallback
    #[test]
    fn does_not_use_fallback_for_non_retryable_error() {
        let primary = MockProvider::failure(AIError::Authentication);
        let fallback = MockProvider::success();
        let gateway = AIGateway::new();

        let result = runtime().block_on(
            gateway.generate_with_fallback(
                &primary,
                Some((&fallback, request())),
                request(),
            ),
        );

        assert_eq!(result.unwrap_err(), AIError::Authentication);
    }

    // Error utama dikembalikan jika fallback tidak tersedia
    #[test]
    fn returns_primary_error_when_fallback_is_unavailable() {
        let primary = MockProvider::failure(AIError::Network);
        let gateway = AIGateway::new();

        let result = runtime().block_on(
            gateway.generate_with_fallback(
                &primary,
                None,
                request(),
            ),
        );

        assert_eq!(result.unwrap_err(), AIError::Network);
    }
}
