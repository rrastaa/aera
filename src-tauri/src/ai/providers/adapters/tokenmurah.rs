use serde::{Deserialize, Serialize};

use crate::ai::error::AIError;
use crate::ai::providers::{
    AIMessage, AIProvider, AIRequest, AIResponse, StreamCancelToken, StreamProvider,
    await_or_cancel,
};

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
        let endpoint = format!("{}/models", self.config.base_url.trim_end_matches('/'));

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
    #[serde(skip_serializing_if = "Option::is_none")]
    stream: Option<bool>,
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

#[derive(Deserialize)]
struct StreamChatResponse {
    choices: Vec<StreamChoice>,
}

#[derive(Deserialize)]
struct StreamChoice {
    delta: StreamDelta,
}

#[derive(Deserialize)]
struct StreamDelta {
    content: Option<String>,
}

// Memetakan seluruh AIMessage ke format pesan OpenAI-compatible dengan role dan content asli
fn build_chat_messages(messages: &[AIMessage]) -> Vec<ChatMessage<'_>> {
    messages
        .iter()
        .map(|msg| ChatMessage {
            role: &msg.role,
            content: &msg.content,
        })
        .collect()
}

// Mengekstrak teks delta dari satu baris SSE OpenAI-compatible
fn parse_sse_line(line: &str) -> Result<Option<String>, ()> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(':') {
        return Ok(None);
    }

    let Some(data) = trimmed.strip_prefix("data:") else {
        return Ok(None);
    };

    let data = data.trim();
    if data == "[DONE]" {
        return Err(());
    }

    if let Ok(parsed) = serde_json::from_str::<StreamChatResponse>(data) {
        let delta = parsed
            .choices
            .into_iter()
            .next()
            .and_then(|choice| choice.delta.content)
            .filter(|text| !text.is_empty());
        return Ok(delta);
    }

    Ok(None)
}

impl TokenMurahProvider {
    // Mengirim request streaming SSE dan meneruskan chunk secara progresif dengan pembatalan responsif
    pub async fn generate_stream<F>(
        &self,
        request: AIRequest,
        cancel_token: &StreamCancelToken,
        mut on_chunk: F,
    ) -> Result<AIResponse, AIError>
    where
        F: FnMut(&str) -> bool + Send,
    {
        if cancel_token.is_cancelled() {
            return Err(AIError::Cancelled);
        }

        let endpoint = format!(
            "{}/chat/completions",
            self.config.base_url.trim_end_matches('/')
        );

        let payload = ChatRequest {
            model: &request.model,
            messages: build_chat_messages(&request.messages),
            max_tokens: 1024,
            stream: Some(true),
        };

        let send_result = await_or_cancel(
            self.client
                .post(&endpoint)
                .bearer_auth(&self.config.api_key)
                .json(&payload)
                .send(),
            cancel_token,
        )
        .await;

        let mut response = match send_result {
            Some(Ok(resp)) => resp,
            Some(Err(error)) => return Err(classify_request_error(error)),
            None => return Err(AIError::Cancelled),
        };

        let status = response.status();
        if !status.is_success() {
            return Err(classify_http_error(status));
        }

        let mut buffer = String::new();
        let mut full_content = String::new();
        let mut done = false;

        while !done {
            // Menghentikan pembacaan HTTP body segera ketika pengguna membatalkan stream
            let chunk_result = await_or_cancel(response.chunk(), cancel_token).await;
            let chunk = match chunk_result {
                Some(Ok(Some(bytes))) => bytes,
                Some(Ok(None)) => break,
                Some(Err(error)) => return Err(classify_request_error(error)),
                None => return Err(AIError::Cancelled),
            };

            buffer.push_str(&String::from_utf8_lossy(&chunk));

            while let Some(newline_idx) = buffer.find('\n') {
                let line = buffer[..newline_idx].to_string();
                buffer.drain(..=newline_idx);

                match parse_sse_line(&line) {
                    Ok(Some(delta)) => {
                        full_content.push_str(&delta);
                        if !on_chunk(&delta) || cancel_token.is_cancelled() {
                            return Err(AIError::Cancelled);
                        }
                    }
                    Ok(None) => {}
                    Err(()) => {
                        done = true;
                        break;
                    }
                }
            }
        }

        if !done && !buffer.trim().is_empty() {
            if let Ok(Some(delta)) = parse_sse_line(&buffer) {
                full_content.push_str(&delta);
                if !on_chunk(&delta) || cancel_token.is_cancelled() {
                    return Err(AIError::Cancelled);
                }
            }
        }

        if full_content.is_empty() {
            return Err(AIError::Unknown(
                "TokenMurah returned an empty stream".to_string(),
            ));
        }

        Ok(AIResponse {
            content: full_content,
            model: request.model,
            provider: StreamProvider::name(self).to_string(),
        })
    }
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

// Mengklasifikasikan error transport HTTP termasuk timeout dan koneksi terputus saat membaca chunk
fn classify_request_error(error: reqwest::Error) -> AIError {
    if error.is_timeout() {
        AIError::Timeout
    } else if error.is_connect() || (error.is_body() && !error.is_decode()) {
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
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<AIResponse, AIError>> + Send + '_>>
    {
        Box::pin(async move {
            let endpoint = format!(
                "{}/chat/completions",
                self.config.base_url.trim_end_matches('/')
            );

            let payload = ChatRequest {
                model: &request.model,
                messages: build_chat_messages(&request.messages),
                max_tokens: 1024,
                stream: None,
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

            let body = response.text().await.map_err(classify_request_error)?;

            if !status.is_success() {
                return Err(classify_http_error(status));
            }

            let result: ChatResponse =
                serde_json::from_str(&body).map_err(|error| AIError::Unknown(error.to_string()))?;

            let content = result
                .choices
                .into_iter()
                .next()
                .ok_or_else(|| AIError::Unknown("TokenMurah returned no choices".to_string()))?
                .message
                .content;

            Ok(AIResponse {
                content,
                model: request.model,
                provider: AIProvider::name(self).to_string(),
            })
        })
    }
}

impl StreamProvider for TokenMurahProvider {
    fn name(&self) -> &str {
        "TokenMurah"
    }

    // Mendelegasikan streaming ke method generate_stream yang sudah ada
    fn stream_generate<'a>(
        &'a self,
        request: AIRequest,
        cancel_token: &'a StreamCancelToken,
        on_chunk: &'a mut (dyn FnMut(&str) -> bool + Send),
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<AIResponse, AIError>> + Send + 'a>>
    {
        Box::pin(self.generate_stream(request, cancel_token, on_chunk))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_openai_sse_lines() {
        assert_eq!(parse_sse_line(""), Ok(None));
        assert_eq!(parse_sse_line(": keep-alive"), Ok(None));
        assert_eq!(
            parse_sse_line(r#"data: {"choices":[{"delta":{"content":"Hello"}}]}"#),
            Ok(Some("Hello".to_string()))
        );
        assert_eq!(
            parse_sse_line(r#"data: {"choices":[{"delta":{}}]}"#),
            Ok(None)
        );
        assert_eq!(parse_sse_line("data: [DONE]"), Err(()));
    }

    #[test]
    fn maps_all_ai_messages_with_roles_and_contents() {
        let input = vec![
            AIMessage {
                role: "system".to_string(),
                content: "You are Aera.".to_string(),
            },
            AIMessage {
                role: "user".to_string(),
                content: "Hi".to_string(),
            },
            AIMessage {
                role: "assistant".to_string(),
                content: "Hello!".to_string(),
            },
        ];

        let mapped = build_chat_messages(&input);
        assert_eq!(mapped.len(), 3);
        assert_eq!(mapped[0].role, "system");
        assert_eq!(mapped[0].content, "You are Aera.");
        assert_eq!(mapped[1].role, "user");
        assert_eq!(mapped[1].content, "Hi");
        assert_eq!(mapped[2].role, "assistant");
        assert_eq!(mapped[2].content, "Hello!");
    }

    // Memastikan HTTP 502 diklasifikasikan sebagai AIError::Server { status: 502 } dan retryable
    #[test]
    fn classifies_502_as_retryable_server_error() {
        let error = classify_http_error(reqwest::StatusCode::BAD_GATEWAY);
        assert_eq!(error, AIError::Server { status: 502 });
        assert!(error.is_retryable());
    }

    // Memastikan HTTP 400 diklasifikasikan sebagai AIError::InvalidRequest { status: 400 } dan tidak retryable
    #[test]
    fn classifies_400_as_non_retryable_invalid_request() {
        let error = classify_http_error(reqwest::StatusCode::BAD_REQUEST);
        assert_eq!(error, AIError::InvalidRequest { status: 400 });
        assert!(!error.is_retryable());
    }

    // Memastikan HTTP 429 diklasifikasikan sebagai AIError::RateLimited dan retryable
    #[test]
    fn classifies_429_as_retryable_rate_limited() {
        let error = classify_http_error(reqwest::StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(error, AIError::RateLimited);
        assert!(error.is_retryable());
    }
}
