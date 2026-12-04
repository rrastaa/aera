
use super::{AIError, AIProvider, AIRequest, AIResponse};

pub struct MockProvider {
    error: Option<AIError>,
}

impl MockProvider {
    pub fn success() -> Self {
        Self { error: None }
    }

    pub fn failure(error: AIError) -> Self {
        Self { error: Some(error) }
    }
}

impl AIProvider for MockProvider {
    fn name(&self) -> &str {
        "Mock Provider"
    }

    fn generate(
        &self,
        request: AIRequest,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                Output = Result<AIResponse, AIError>
            > + Send + '_
        >
    > {
        Box::pin(async move {
            if let Some(error) = &self.error {
                return Err(error.clone());
            }

            let latest_message = request
                .messages
                .iter()
                .rev()
                .find(|msg| msg.role == "user")
                .or_else(|| request.messages.last())
                .map(|msg| msg.content.as_str())
                .unwrap_or("");

            Ok(AIResponse {
                content: format!(
                    "Halo! Aku Aera. Aku menerima pesanmu: {}",
                    latest_message
                ),
                model: request.model,
                provider: self.name().to_string(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::providers::AIMessage;

    #[test]
    fn mock_provider_returns_success() {
        let provider = MockProvider::success();

        let request = AIRequest {
            messages: vec![AIMessage {
                role: "user".to_string(),
                content: "Hello Aera".to_string(),
            }],
            model: "mock-model".to_string(),
        };

        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();

        let result = runtime.block_on(provider.generate(request));

        assert!(result.is_ok());
        assert!(result.unwrap().content.contains("Hello Aera"));
    }

    #[test]
    fn mock_provider_returns_failure() {
        let provider = MockProvider::failure(AIError::Network);

        let request = AIRequest {
            messages: vec![AIMessage {
                role: "user".to_string(),
                content: "Hello Aera".to_string(),
            }],
            model: "mock-model".to_string(),
        };

        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();

        let result = runtime.block_on(provider.generate(request));

        assert_eq!(result.unwrap_err(), AIError::Network);
    }
}
