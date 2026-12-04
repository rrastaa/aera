
use serde::{Deserialize, Serialize};

use crate::ai::error::AIError;
use crate::ai::providers::{AIProvider, AIRequest, AIResponse};

use super::ProviderConfig;

#[derive(Deserialize)]
struct ModelListResponse {
    data: Vec<ModelInfo>,
}

#[derive(Deserialize)]
struct ModelInfo {
    id: String,
}

pub struct TokenMurahProvider {
    client: reqwest::Client,
    config: ProviderConfig,
}

impl TokenMurahProvider {
    pub fn new(config: ProviderConfig) -> Self {
        Self {
            client: reqwest::Client::new(),
            config,
        }
    }

    pub async fn list_models(&self) -> Result<Vec<String>, String> {
        let endpoint = format!(
            "{}/models",
            self.config.base_url.trim_end_matches('/')
        );

        let response = self
            .client
            .get(&endpoint)
            .bearer_auth(&self.config.api_key)
            .send()
            .await
            .map_err(|error| format!("TokenMurah connection error: {error}"))?;

        let status = response.status();

        if !status.is_success() {
            return Err(format!("TokenMurah API error: {status}"));
        }

        let result: ModelListResponse = response
            .json()
            .await
            .map_err(|error| format!("Invalid model catalog: {error}"))?;

        Ok(result.data.into_iter().map(|model| model.id).collect())
    }
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: Vec<ChatMessage<'a>>,
    max_tokens: u32,
}

#[derive(Serialize)]
struct ChatMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatResponseMessage,
}

#[derive(Deserialize)]
struct ChatResponseMessage {
    content: String,
}

fn classify_http_error(status: reqwest::StatusCode) -> AIError {
    let code = status.as_u16();

    match code {
        401 | 403 => AIError::Authentication,
        429 => AIError::RateLimited,
        400..=499 => AIError::InvalidRequest { status: code },
        500..=599 => AIError::Server { status: code },
        _ => AIError::Unknown(format!("HTTP error: {status}")),
    }
}

fn classify_request_error(error: reqwest::Error) -> AIError {
    if error.is_timeout() {
        AIError::Timeout
    } else if error.is_connect() {
        AIError::Network
    } else {
        AIError::Unknown(error.to_string())
    }
}

impl AIProvider for TokenMurahProvider {
    fn name(&self) -> &str {
        "TokenMurah"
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
            let endpoint = format!(
                "{}/chat/completions",
                self.config.base_url.trim_end_matches('/')
            );

            let payload = ChatRequest {
                model: &request.model,
                messages: vec![ChatMessage {
                    role: "user",
                    content: &request.message,
                }],
                max_tokens: 1024,
            };

            let response = self
                .client
                .post(&endpoint)
                .bearer_auth(&self.config.api_key)
                .json(&payload)
                .send()
                .await
                .map_err(classify_request_error)?;

            let status = response.status();

            let body = response
                .text()
                .await
                .map_err(classify_request_error)?;

            if !status.is_success() {
                return Err(classify_http_error(status));
            }

            let result: ChatResponse = serde_json::from_str(&body)
                .map_err(|error| AIError::Unknown(error.to_string()))?;

            let content = result
                .choices
                .into_iter()
                .next()
                .ok_or_else(|| {
                    AIError::Unknown(
                        "TokenMurah returned no choices".to_string()
                    )
                })?
                .message
                .content;

            Ok(AIResponse {
                content,
                model: request.model,
                provider: self.name().to_string(),
            })
        })
    }
}
