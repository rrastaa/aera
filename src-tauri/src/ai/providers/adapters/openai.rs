use serde::{Deserialize, Serialize};
use std::fmt;
use std::future::Future;
use std::pin::Pin;

use crate::ai::error::AIError;
use crate::ai::providers::{
    AIFileAttachment, AIMessage, AIProvider, AIRequest, AIResponse, ProviderCapabilities,
    StreamCancelToken, StreamProvider, VariantCapableProvider, await_or_cancel,
};

use super::{ProviderConfig, build_shared_http_client};

pub const OPENAI_DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";

pub struct OpenAIProvider {
    client: reqwest::Client,
    config: ProviderConfig,
}

impl fmt::Debug for OpenAIProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenAIProvider")
            .field("base_url", &self.config.base_url)
            .field("api_key", &"[REDACTED]")
            .finish()
    }
}

#[derive(Deserialize)]
struct OpenAIModelListResponse {
    data: Vec<OpenAIModelItem>,
}

#[derive(Deserialize)]
struct OpenAIModelItem {
    id: String,
}

#[derive(Serialize)]
struct OpenAIChatRequest<'a> {
    model: &'a str,
    messages: Vec<OpenAIChatMessage<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_completion_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stream: Option<bool>,
}

#[derive(Serialize)]
struct OpenAIChatMessage<'a> {
    role: &'a str,
    content: OpenAIMessageContent<'a>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum OpenAIMessageContent<'a> {
    Text(&'a str),
    Parts(Vec<serde_json::Value>),
}

#[derive(Deserialize)]
struct OpenAIChatResponse {
    choices: Vec<OpenAIChatChoice>,
}

#[derive(Deserialize)]
struct OpenAIChatChoice {
    message: OpenAIResponseMessage,
}

#[derive(Deserialize)]
struct OpenAIResponseMessage {
    content: Option<String>,
}

#[derive(Deserialize)]
struct OpenAIStreamChunk {
    #[serde(default)]
    choices: Vec<OpenAIStreamChoice>,
    #[serde(default)]
    error: Option<OpenAIErrorDetail>,
}

#[derive(Deserialize)]
struct OpenAIStreamChoice {
    delta: OpenAIStreamDelta,
}

#[derive(Deserialize)]
struct OpenAIStreamDelta {
    content: Option<String>,
}

#[derive(Deserialize)]
struct OpenAIErrorEnvelope {
    error: OpenAIErrorDetail,
}

#[derive(Deserialize)]
struct OpenAIErrorDetail {
    message: Option<String>,
    #[serde(rename = "type")]
    error_type: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
enum SseParseOutcome {
    Ignore,
    Delta(String),
    Done,
    StreamError(String),
}

fn map_messages_with_attachments<'a>(
    messages: &'a [AIMessage],
    attachments: &[AIFileAttachment],
) -> Vec<OpenAIChatMessage<'a>> {
    let last_user_idx = messages.iter().rposition(|m| m.role == "user");
    messages
        .iter()
        .enumerate()
        .map(|(idx, m)| {
            if !attachments.is_empty() && Some(idx) == last_user_idx {
                let mut parts: Vec<serde_json::Value> = vec![serde_json::json!({
                    "type": "text",
                    "text": m.content,
                })];
                for att in attachments {
                    if att.mime_type.starts_with("image/") {
                        if let Some(b64) = &att.inline_base64 {
                            parts.push(serde_json::json!({
                                "type": "image_url",
                                "image_url": {
                                    "url": format!("data:{};base64,{}", att.mime_type, b64)
                                }
                            }));
                            continue;
                        }
                    }
                    if att.mime_type.eq_ignore_ascii_case("application/pdf") {
                        if let Some(b64) = &att.inline_base64 {
                            parts.push(serde_json::json!({
                                "type": "file",
                                "file": {
                                    "filename": att.filename,
                                    "file_data": format!("data:application/pdf;base64,{}", b64)
                                }
                            }));
                            continue;
                        }
                    }
                    if let Some(text) = &att.adapted_text {
                        parts.push(serde_json::json!({
                            "type": "text",
                            "text": text
                        }));
                    }
                }
                OpenAIChatMessage {
                    role: &m.role,
                    content: OpenAIMessageContent::Parts(parts),
                }
            } else {
                OpenAIChatMessage {
                    role: &m.role,
                    content: OpenAIMessageContent::Text(&m.content),
                }
            }
        })
        .collect()
}

fn parse_openai_sse_line(line: &str) -> SseParseOutcome {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(':') || trimmed.starts_with("event:") {
        return SseParseOutcome::Ignore;
    }

    let Some(raw_data) = trimmed.strip_prefix("data:") else {
        return SseParseOutcome::Ignore;
    };

    let data = raw_data.trim();
    if data == "[DONE]" {
        return SseParseOutcome::Done;
    }

    match serde_json::from_str::<OpenAIStreamChunk>(data) {
        Ok(chunk) => {
            if let Some(err) = chunk.error {
                let reason = err
                    .message
                    .or(err.error_type)
                    .unwrap_or_else(|| "OpenAI stream error".to_string());
                return SseParseOutcome::StreamError(reason);
            }

            let delta = chunk
                .choices
                .into_iter()
                .next()
                .and_then(|c| c.delta.content)
                .filter(|t| !t.is_empty());

            match delta {
                Some(text) => SseParseOutcome::Delta(text),
                None => SseParseOutcome::Ignore,
            }
        }
        Err(_) => SseParseOutcome::Ignore,
    }
}

fn classify_openai_http_error(status: reqwest::StatusCode, _body: &str) -> AIError {
    let code = status.as_u16();
    match code {
        401 | 403 => AIError::Authentication,
        429 => AIError::RateLimited,
        400..=499 => AIError::InvalidRequest { status: code },
        500..=599 => AIError::Server { status: code },
        _ => AIError::Unknown(format!("OpenAI HTTP error: {code}")),
    }
}

fn classify_transport_error(error: reqwest::Error) -> AIError {
    if error.is_timeout() {
        AIError::Timeout
    } else if error.is_connect() || (error.is_body() && !error.is_decode()) {
        AIError::Network
    } else {
        AIError::Unknown("OpenAI transport error".to_string())
    }
}

impl OpenAIProvider {
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn new(config: ProviderConfig) -> Self {
        Self::with_client(build_shared_http_client(), config)
    }

    pub fn with_client(client: reqwest::Client, config: ProviderConfig) -> Self {
        Self { client, config }
    }

    pub const fn capabilities() -> ProviderCapabilities {
        ProviderCapabilities::full()
    }

    /// Mengambil daftar ID model resmi dari `GET /v1/models` OpenAI menggunakan API key tertentu.
    pub async fn list_models_for_key(&self, api_key: &str) -> Result<Vec<String>, String> {
        let endpoint = format!("{}/models", self.config.base_url.trim_end_matches('/'));

        let response = self
            .client
            .get(&endpoint)
            .bearer_auth(api_key)
            .timeout(self.config.timeout)
            .send()
            .await
            .map_err(|err| {
                if err.is_timeout() {
                    "OpenAI model listing timed out".to_string()
                } else {
                    "OpenAI connection failed while listing models".to_string()
                }
            })?;

        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|_| "Failed to read OpenAI models response".to_string())?;

        if !status.is_success() {
            let detail = serde_json::from_str::<OpenAIErrorEnvelope>(&body)
                .ok()
                .and_then(|e| e.error.message)
                .unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
            return Err(format!(
                "OpenAI API error ({}): {}",
                status.as_u16(),
                detail
            ));
        }

        let parsed: OpenAIModelListResponse = serde_json::from_str(&body)
            .map_err(|_| "Invalid OpenAI model list payload".to_string())?;

        let mut models: Vec<String> = parsed.data.into_iter().map(|m| m.id).collect();
        models.sort();
        models.dedup();
        Ok(models)
    }

    /// Mengambil daftar ID model resmi dari `GET /v1/models` OpenAI.
    #[allow(dead_code)]
    pub async fn list_models(&self) -> Result<Vec<String>, String> {
        self.list_models_for_key(&self.config.api_key).await
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub async fn generate_stream<F>(
        &self,
        request: AIRequest,
        cancel_token: &StreamCancelToken,
        on_chunk: F,
    ) -> Result<AIResponse, AIError>
    where
        F: FnMut(&str) -> bool + Send,
    {
        self.generate_stream_for_key(request, &self.config.api_key, cancel_token, on_chunk)
            .await
    }

    pub async fn generate_stream_for_key<F>(
        &self,
        request: AIRequest,
        api_key: &str,
        cancel_token: &StreamCancelToken,
        mut on_chunk: F,
    ) -> Result<AIResponse, AIError>
    where
        F: FnMut(&str) -> bool + Send,
    {
        if cancel_token.is_cancelled() {
            return Err(AIError::Cancelled);
        }

        if request.model.trim().is_empty() {
            return Err(AIError::InvalidRequest { status: 400 });
        }

        let endpoint = format!(
            "{}/chat/completions",
            self.config.base_url.trim_end_matches('/')
        );

        let payload = OpenAIChatRequest {
            model: &request.model,
            messages: map_messages_with_attachments(&request.messages, &request.attachments),
            max_completion_tokens: None,
            stream: Some(true),
        };

        let send_result = await_or_cancel(
            self.client
                .post(&endpoint)
                .bearer_auth(api_key)
                .timeout(self.config.timeout)
                .json(&payload)
                .send(),
            cancel_token,
        )
        .await;

        let mut response = match send_result {
            Some(Ok(resp)) => resp,
            Some(Err(err)) => return Err(classify_transport_error(err)),
            None => return Err(AIError::Cancelled),
        };

        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(classify_openai_http_error(status, &body));
        }

        let mut buffer = String::new();
        let mut full_content = String::new();
        let mut done = false;

        while !done {
            let chunk_result = await_or_cancel(response.chunk(), cancel_token).await;
            let chunk = match chunk_result {
                Some(Ok(Some(bytes))) => bytes,
                Some(Ok(None)) => break,
                Some(Err(err)) => return Err(classify_transport_error(err)),
                None => return Err(AIError::Cancelled),
            };

            buffer.push_str(&String::from_utf8_lossy(&chunk));

            while let Some(newline_idx) = buffer.find('\n') {
                let line = buffer[..newline_idx].to_string();
                buffer.drain(..=newline_idx);

                match parse_openai_sse_line(&line) {
                    SseParseOutcome::Delta(delta) => {
                        full_content.push_str(&delta);
                        if !on_chunk(&delta) || cancel_token.is_cancelled() {
                            return Err(AIError::Cancelled);
                        }
                    }
                    SseParseOutcome::Done => {
                        done = true;
                        break;
                    }
                    SseParseOutcome::StreamError(reason) => {
                        return Err(AIError::Unknown(reason));
                    }
                    SseParseOutcome::Ignore => {}
                }
            }
        }

        if !done && !buffer.trim().is_empty() {
            match parse_openai_sse_line(&buffer) {
                SseParseOutcome::Delta(delta) => {
                    full_content.push_str(&delta);
                    if !on_chunk(&delta) || cancel_token.is_cancelled() {
                        return Err(AIError::Cancelled);
                    }
                }
                SseParseOutcome::StreamError(reason) => {
                    return Err(AIError::Unknown(reason));
                }
                _ => {}
            }
        }

        if full_content.is_empty() {
            return Err(AIError::Unknown(
                "OpenAI returned an empty stream".to_string(),
            ));
        }

        Ok(AIResponse::new(
            full_content,
            request.model,
            StreamProvider::name(self),
        ))
    }
}

impl OpenAIProvider {
    pub async fn generate_for_key(
        &self,
        request: AIRequest,
        api_key: &str,
    ) -> Result<AIResponse, AIError> {
        if request.model.trim().is_empty() {
            return Err(AIError::InvalidRequest { status: 400 });
        }

        let endpoint = format!(
            "{}/chat/completions",
            self.config.base_url.trim_end_matches('/')
        );

        let payload = OpenAIChatRequest {
            model: &request.model,
            messages: map_messages_with_attachments(&request.messages, &request.attachments),
            max_completion_tokens: None,
            stream: None,
        };

        let response = self
            .client
            .post(&endpoint)
            .bearer_auth(api_key)
            .timeout(self.config.timeout)
            .json(&payload)
            .send()
            .await
            .map_err(classify_transport_error)?;

        let status = response.status();
        let body = response.text().await.map_err(classify_transport_error)?;

        if !status.is_success() {
            return Err(classify_openai_http_error(status, &body));
        }

        let parsed: OpenAIChatResponse = serde_json::from_str(&body)
            .map_err(|_| AIError::Unknown("Invalid OpenAI response JSON".to_string()))?;

        let content = parsed
            .choices
            .into_iter()
            .next()
            .and_then(|c| c.message.content)
            .filter(|c| !c.is_empty())
            .ok_or_else(|| AIError::Unknown("OpenAI returned empty content".to_string()))?;

        Ok(AIResponse::new(
            content,
            request.model,
            AIProvider::name(self),
        ))
    }
}

impl AIProvider for OpenAIProvider {
    fn name(&self) -> &str {
        "OpenAI Direct"
    }

    fn generate(
        &self,
        request: AIRequest,
    ) -> Pin<Box<dyn Future<Output = Result<AIResponse, AIError>> + Send + '_>> {
        Box::pin(async move { self.generate_for_key(request, &self.config.api_key).await })
    }
}

impl StreamProvider for OpenAIProvider {
    fn name(&self) -> &str {
        "OpenAI Direct"
    }

    fn stream_generate<'a>(
        &'a self,
        request: AIRequest,
        cancel_token: &'a StreamCancelToken,
        on_chunk: &'a mut (dyn FnMut(&str) -> bool + Send),
    ) -> Pin<Box<dyn Future<Output = Result<AIResponse, AIError>> + Send + 'a>> {
        Box::pin(self.generate_stream_for_key(
            request,
            &self.config.api_key,
            cancel_token,
            on_chunk,
        ))
    }
}

impl VariantCapableProvider for OpenAIProvider {
    fn generate_with_api_key<'a>(
        &'a self,
        request: AIRequest,
        api_key: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<AIResponse, AIError>> + Send + 'a>> {
        Box::pin(self.generate_for_key(request, api_key))
    }

    fn stream_generate_with_api_key<'a>(
        &'a self,
        request: AIRequest,
        api_key: &'a str,
        cancel_token: &'a StreamCancelToken,
        on_chunk: &'a mut (dyn FnMut(&str) -> bool + Send),
    ) -> Pin<Box<dyn Future<Output = Result<AIResponse, AIError>> + Send + 'a>> {
        Box::pin(self.generate_stream_for_key(request, api_key, cancel_token, on_chunk))
    }

    fn list_models_with_api_key<'a>(
        &'a self,
        api_key: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<String>, String>> + Send + 'a>> {
        Box::pin(self.list_models_for_key(api_key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    fn sample_request() -> AIRequest {
        AIRequest {
            model: "gpt-6-luna".to_string(),
            messages: vec![
                AIMessage {
                    role: "system".to_string(),
                    content: "You are AERA.".to_string(),
                },
                AIMessage {
                    role: "user".to_string(),
                    content: "Hello OpenAI".to_string(),
                },
            ],
            attachments: Vec::new(),
            fast_mode: false,
        }
    }

    fn spawn_mock_http_server<F>(handler: F) -> String
    where
        F: FnOnce(String, std::net::TcpStream) + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                handler(req, stream);
            }
        });
        format!("http://{}/v1", addr)
    }

    #[test]
    fn debug_redacts_api_key() {
        let provider = OpenAIProvider::new(ProviderConfig::new(
            OPENAI_DEFAULT_BASE_URL,
            "sk-super-secret-value",
        ));
        let debug_str = format!("{provider:?}");
        assert!(!debug_str.contains("sk-super-secret-value"));
        assert!(debug_str.contains("[REDACTED]"));
    }

    #[test]
    fn standard_generation_succeeds_and_uses_bearer_auth_without_legacy_max_tokens() {
        let base_url = spawn_mock_http_server(|req_text, mut stream| {
            let lower = req_text.to_lowercase();
            assert!(lower.contains("authorization: bearer sk-test-openai"));
            assert!(!req_text.contains("\"max_tokens\""));
            assert!(req_text.contains("\"gpt-6-luna\""));

            let body = r#"{"id":"chatcmpl-1","choices":[{"index":0,"message":{"role":"assistant","content":"Hello from OpenAI Direct!"}}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        });

        let provider = OpenAIProvider::new(ProviderConfig::new(base_url, "sk-test-openai"));
        let res = runtime()
            .block_on(provider.generate(sample_request()))
            .unwrap();
        assert_eq!(res.content, "Hello from OpenAI Direct!");
        assert_eq!(res.provider, "OpenAI Direct");
        assert_eq!(res.model, "gpt-6-luna");
    }

    #[test]
    fn streaming_delivers_incremental_sse_chunks_and_ignores_malformed_events() {
        let base_url = spawn_mock_http_server(|_req, mut stream| {
            let sse = concat!(
                ": keep-alive\n\n",
                "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\n\n",
                "data: {malformed-json-line}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"Aera!\"}}]}\n\n",
                "data: [DONE]\n\n"
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                sse.len(),
                sse
            );
            let _ = stream.write_all(resp.as_bytes());
        });

        let provider = OpenAIProvider::new(ProviderConfig::new(base_url, "sk-test"));
        let token = StreamCancelToken::new();
        let mut chunks = Vec::new();
        let res = runtime()
            .block_on(provider.generate_stream(sample_request(), &token, |delta| {
                chunks.push(delta.to_string());
                true
            }))
            .unwrap();

        assert_eq!(chunks, vec!["Hello ", "Aera!"]);
        assert_eq!(res.content, "Hello Aera!");
    }

    #[test]
    fn cancellation_during_streaming_aborts_immediately() {
        let base_url = spawn_mock_http_server(|_req, mut stream| {
            let sse = concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"First \"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"Second\"}}]}\n\n",
                "data: [DONE]\n\n"
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                sse.len(),
                sse
            );
            let _ = stream.write_all(resp.as_bytes());
        });

        let provider = OpenAIProvider::new(ProviderConfig::new(base_url, "sk-test"));
        let token = StreamCancelToken::new();
        let token_clone = token.clone();
        let mut chunks = Vec::new();
        let err = runtime()
            .block_on(provider.generate_stream(sample_request(), &token, |delta| {
                chunks.push(delta.to_string());
                token_clone.cancel();
                false
            }))
            .unwrap_err();

        assert_eq!(err, AIError::Cancelled);
        assert_eq!(chunks, vec!["First "]);
    }

    #[test]
    fn maps_http_errors_and_timeouts_correctly() {
        for (status_line, expected) in [
            ("401 Unauthorized", AIError::Authentication),
            ("400 Bad Request", AIError::InvalidRequest { status: 400 }),
            ("429 Too Many Requests", AIError::RateLimited),
            ("503 Service Unavailable", AIError::Server { status: 503 }),
        ] {
            let base_url = spawn_mock_http_server(move |_req, mut stream| {
                let body = r#"{"error":{"message":"fail","type":"error"}}"#;
                let resp = format!(
                    "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    status_line,
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
            });

            let provider = OpenAIProvider::new(ProviderConfig::new(base_url, "sk-test"));
            let err = runtime()
                .block_on(provider.generate(sample_request()))
                .unwrap_err();
            assert_eq!(err, expected);
        }

        // Timeout test
        let slow_url = spawn_mock_http_server(|_req, _stream| {
            std::thread::sleep(Duration::from_millis(200));
        });
        let fast_timeout_cfg =
            ProviderConfig::new(slow_url, "sk-test").with_timeout(Duration::from_millis(35));
        let provider = OpenAIProvider::new(fast_timeout_cfg);
        let err = runtime()
            .block_on(provider.generate(sample_request()))
            .unwrap_err();
        assert_eq!(err, AIError::Timeout);
    }

    #[test]
    fn lists_models_from_v1_models_endpoint() {
        let base_url = spawn_mock_http_server(|req_text, mut stream| {
            assert!(req_text.starts_with("GET /v1/models"));
            let body = r#"{"data":[{"id":"gpt-6.1-sol"},{"id":"gpt-6-luna"},{"id":"gpt-6-luna"}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        });

        let provider = OpenAIProvider::new(ProviderConfig::new(base_url, "sk-test"));
        let models = runtime().block_on(provider.list_models()).unwrap();
        assert_eq!(
            models,
            vec!["gpt-6-luna".to_string(), "gpt-6.1-sol".to_string()]
        );
    }
}
