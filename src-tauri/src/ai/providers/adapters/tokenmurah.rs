use serde::{Deserialize, Serialize};
use std::future::Future;
use std::pin::Pin;

use crate::ai::error::AIError;
use crate::ai::providers::{
    AIFileAttachment, AIMessage, AIProvider, AIRequest, AIResponse, StreamCancelToken,
    StreamProvider, VariantCapableProvider, await_or_cancel,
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

impl std::fmt::Debug for TokenMurahProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenMurahProvider")
            .field("base_url", &self.config.base_url)
            .field("api_key", &"[REDACTED]")
            .field("timeout", &self.config.timeout)
            .finish()
    }
}

impl TokenMurahProvider {
    #[allow(dead_code)]
    pub fn new(config: ProviderConfig) -> Self {
        Self::with_client(super::build_shared_http_client(), config)
    }

    pub fn with_client(client: reqwest::Client, config: ProviderConfig) -> Self {
        Self { client, config }
    }

    #[allow(dead_code)]
    pub async fn list_models(&self) -> Result<Vec<String>, String> {
        self.list_models_for_key(&self.config.api_key).await
    }

    pub async fn list_models_for_key(&self, api_key: &str) -> Result<Vec<String>, String> {
        self.list_models_for_key_with_base_url(api_key, None).await
    }

    pub async fn list_models_for_key_with_base_url(
        &self,
        api_key: &str,
        base_url: Option<&str>,
    ) -> Result<Vec<String>, String> {
        let effective_base = base_url
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.config.base_url);
        let endpoint = format!("{}/models", effective_base.trim_end_matches('/'));

        let response = self
            .client
            .get(&endpoint)
            .header(reqwest::header::ACCEPT, "application/json")
            .bearer_auth(api_key)
            .send()
            .await
            .map_err(|error| format!("Connection error ({endpoint}): {error}"))?;

        let status = response.status();

        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            let snippet: String = body.trim().chars().take(180).collect();
            if snippet.is_empty() {
                return Err(format!("API error {status} from {endpoint}"));
            }
            return Err(format!("API error {status} from {endpoint}: {snippet}"));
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
    #[serde(skip_serializing_if = "Option::is_none")]
    stream: Option<bool>,
}

#[derive(Serialize)]
struct ChatMessage<'a> {
    role: &'a str,
    content: ChatMessageContent<'a>,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum ChatMessageContent<'a> {
    Text(&'a str),
    Parts(Vec<serde_json::Value>),
}

impl PartialEq<&str> for ChatMessageContent<'_> {
    fn eq(&self, other: &&str) -> bool {
        match self {
            ChatMessageContent::Text(s) => s == other,
            ChatMessageContent::Parts(_) => false,
        }
    }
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
    #[serde(default)]
    delta: StreamDelta,
    #[serde(default)]
    finish_reason: Option<String>,
}

#[derive(Default, Deserialize)]
struct StreamDelta {
    content: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
struct ParsedSseLine {
    delta: Option<String>,
    finish_reason: Option<String>,
    done: bool,
}

// Memetakan seluruh AIMessage ke format pesan OpenAI-compatible dengan dukungan lampiran multimodal
#[cfg_attr(not(test), allow(dead_code))]
fn build_chat_messages(messages: &[AIMessage]) -> Vec<ChatMessage<'_>> {
    build_chat_messages_with_attachments(messages, &[])
}

fn build_chat_messages_with_attachments<'a>(
    messages: &'a [AIMessage],
    attachments: &[AIFileAttachment],
) -> Vec<ChatMessage<'a>> {
    let last_user_idx = messages.iter().rposition(|m| m.role == "user");
    messages
        .iter()
        .enumerate()
        .map(|(idx, msg)| {
            if !attachments.is_empty() && Some(idx) == last_user_idx {
                let mut parts: Vec<serde_json::Value> = vec![serde_json::json!({
                    "type": "text",
                    "text": msg.content,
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
                    if let Some(text) = &att.adapted_text {
                        parts.push(serde_json::json!({
                            "type": "text",
                            "text": text,
                        }));
                    } else if att.mime_type.eq_ignore_ascii_case("application/pdf") {
                        if let Some(b64) = &att.inline_base64 {
                            parts.push(serde_json::json!({
                                "type": "file",
                                "file": {
                                    "filename": att.filename,
                                    "file_data": format!("data:application/pdf;base64,{}", b64)
                                }
                            }));
                        }
                    }
                }
                ChatMessage {
                    role: &msg.role,
                    content: ChatMessageContent::Parts(parts),
                }
            } else {
                ChatMessage {
                    role: &msg.role,
                    content: ChatMessageContent::Text(&msg.content),
                }
            }
        })
        .collect()
}

// Mengekstrak teks delta, finish_reason, dan status [DONE] dari satu baris SSE OpenAI-compatible
fn parse_sse_line(line: &str) -> ParsedSseLine {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(':') {
        return ParsedSseLine {
            delta: None,
            finish_reason: None,
            done: false,
        };
    }

    let Some(data) = trimmed.strip_prefix("data:") else {
        return ParsedSseLine {
            delta: None,
            finish_reason: None,
            done: false,
        };
    };

    let data = data.trim();
    if data == "[DONE]" {
        return ParsedSseLine {
            delta: None,
            finish_reason: None,
            done: true,
        };
    }

    if let Ok(parsed) = serde_json::from_str::<StreamChatResponse>(data) {
        if let Some(choice) = parsed.choices.into_iter().next() {
            let delta = choice.delta.content.filter(|text| !text.is_empty());
            return ParsedSseLine {
                delta,
                finish_reason: choice.finish_reason,
                done: false,
            };
        }
    }

    ParsedSseLine {
        delta: None,
        finish_reason: None,
        done: false,
    }
}

impl TokenMurahProvider {
    // Mengirim request streaming SSE dengan kredensial eksplisit, UTF-8 safe buffering,
    // dan auto-continuation otomatis bila proxy memutus stream di tengah jalan atau terkena limit panjang.
    pub async fn generate_stream_for_key<F>(
        &self,
        request: AIRequest,
        api_key: &str,
        cancel_token: &StreamCancelToken,
        on_chunk: F,
    ) -> Result<AIResponse, AIError>
    where
        F: FnMut(&str) -> bool + Send,
    {
        self.generate_stream_for_key_with_base_url(request, api_key, None, cancel_token, on_chunk)
            .await
    }

    pub async fn generate_stream_for_key_with_base_url<F>(
        &self,
        request: AIRequest,
        api_key: &str,
        base_url: Option<&str>,
        cancel_token: &StreamCancelToken,
        mut on_chunk: F,
    ) -> Result<AIResponse, AIError>
    where
        F: FnMut(&str) -> bool + Send,
    {
        if cancel_token.is_cancelled() {
            return Err(AIError::Cancelled);
        }

        let effective_base = base_url
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.config.base_url);
        let endpoint = format!(
            "{}/chat/completions",
            effective_base.trim_end_matches('/')
        );
        let stream_timeout = self.config.timeout.max(std::time::Duration::from_secs(300));
        let mut full_content = String::new();
        let mut current_messages = request.messages.clone();

        for pass in 0..=2usize {
            if cancel_token.is_cancelled() {
                return Err(AIError::Cancelled);
            }

            let attachments = if pass == 0 {
                request.attachments.as_slice()
            } else {
                &[]
            };
            let payload = ChatRequest {
                model: &request.model,
                messages: build_chat_messages_with_attachments(&current_messages, attachments),
                stream: Some(true),
            };

            let send_result = await_or_cancel(
                self.client
                    .post(&endpoint)
                    .bearer_auth(api_key)
                    .timeout(stream_timeout)
                    .json(&payload)
                    .send(),
                cancel_token,
            )
            .await;

            let mut response = match send_result {
                Some(Ok(resp)) => resp,
                Some(Err(error)) => {
                    if !full_content.is_empty() && pass > 0 {
                        break;
                    }
                    return Err(classify_request_error(error));
                }
                None => return Err(AIError::Cancelled),
            };

            let status = response.status();
            if !status.is_success() {
                if !full_content.is_empty() && pass > 0 {
                    break;
                }
                return Err(classify_http_error(status));
            }

            let mut raw_buf: Vec<u8> = Vec::new();
            let mut done = false;
            let mut finish_reason: Option<String> = None;
            let mut pass_content = String::new();
            let mut transport_cut = false;

            while !done {
                // Menghentikan pembacaan HTTP body segera ketika pengguna membatalkan stream
                let chunk_result = await_or_cancel(response.chunk(), cancel_token).await;
                let chunk = match chunk_result {
                    Some(Ok(Some(bytes))) => bytes,
                    Some(Ok(None)) => break,
                    Some(Err(error)) => {
                        if !full_content.is_empty() {
                            transport_cut = true;
                            break;
                        }
                        return Err(classify_request_error(error));
                    }
                    None => return Err(AIError::Cancelled),
                };

                raw_buf.extend_from_slice(&chunk);

                while let Some(newline_idx) = raw_buf.iter().position(|&b| b == b'\n') {
                    let line_bytes: Vec<u8> = raw_buf.drain(..=newline_idx).collect();
                    let line = String::from_utf8_lossy(&line_bytes);
                    let parsed = parse_sse_line(&line);
                    if let Some(reason) = parsed.finish_reason {
                        finish_reason = Some(reason);
                    }
                    if let Some(delta) = parsed.delta {
                        pass_content.push_str(&delta);
                        full_content.push_str(&delta);
                        if !on_chunk(&delta) || cancel_token.is_cancelled() {
                            return Err(AIError::Cancelled);
                        }
                    }
                    if parsed.done {
                        done = true;
                        break;
                    }
                }
            }

            if !done && !raw_buf.is_empty() {
                let tail = String::from_utf8_lossy(&raw_buf);
                let parsed = parse_sse_line(&tail);
                if let Some(reason) = parsed.finish_reason {
                    finish_reason = Some(reason);
                }
                if let Some(delta) = parsed.delta {
                    pass_content.push_str(&delta);
                    full_content.push_str(&delta);
                    if !on_chunk(&delta) || cancel_token.is_cancelled() {
                        return Err(AIError::Cancelled);
                    }
                }
                if parsed.done {
                    done = true;
                }
            }

            let hit_length_limit = finish_reason
                .as_deref()
                .map(|r| r.eq_ignore_ascii_case("length") || r.eq_ignore_ascii_case("max_tokens"))
                .unwrap_or(false);
            let ended_cleanly = finish_reason
                .as_deref()
                .map(|r| r.eq_ignore_ascii_case("stop") || r.eq_ignore_ascii_case("tool_calls"))
                .unwrap_or(false);
            let premature_eof = !done && !ended_cleanly;

            if (hit_length_limit || premature_eof || transport_cut)
                && !full_content.is_empty()
                && pass < 2
                && !pass_content.is_empty()
            {
                current_messages = request.messages.clone();
                current_messages.push(AIMessage {
                    role: "assistant".to_string(),
                    content: full_content.clone(),
                });
                current_messages.push(AIMessage {
                    role: "user".to_string(),
                    content: "Your previous response was cut off mid-stream. Continue seamlessly from the exact last character without repeating anything already written.".to_string(),
                });
                continue;
            }

            break;
        }

        if full_content.is_empty() {
            return Err(AIError::Unknown(
                "TokenMurah returned an empty stream".to_string(),
            ));
        }

        Ok(AIResponse::new(
            full_content,
            request.model,
            StreamProvider::name(self).to_string(),
        ))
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

impl TokenMurahProvider {
    pub async fn generate_for_key(
        &self,
        request: AIRequest,
        api_key: &str,
    ) -> Result<AIResponse, AIError> {
        self.generate_for_key_with_base_url(request, api_key, None)
            .await
    }

    pub async fn generate_for_key_with_base_url(
        &self,
        request: AIRequest,
        api_key: &str,
        base_url: Option<&str>,
    ) -> Result<AIResponse, AIError> {
        let effective_base = base_url
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.config.base_url);
        let endpoint = format!(
            "{}/chat/completions",
            effective_base.trim_end_matches('/')
        );

        let payload = ChatRequest {
            model: &request.model,
            messages: build_chat_messages_with_attachments(&request.messages, &request.attachments),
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

        Ok(AIResponse::new(
            content,
            request.model,
            AIProvider::name(self).to_string(),
        ))
    }
}

impl AIProvider for TokenMurahProvider {
    fn name(&self) -> &str {
        "TokenMurah"
    }

    fn generate(
        &self,
        request: AIRequest,
    ) -> Pin<Box<dyn Future<Output = Result<AIResponse, AIError>> + Send + '_>> {
        Box::pin(async move { self.generate_for_key(request, &self.config.api_key).await })
    }
}

impl StreamProvider for TokenMurahProvider {
    fn name(&self) -> &str {
        "TokenMurah"
    }

    // Mendelegasikan streaming ke method generate_stream_for_key tanpa duplikasi kode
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

impl VariantCapableProvider for TokenMurahProvider {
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

    fn generate_with_api_key_and_base_url<'a>(
        &'a self,
        request: AIRequest,
        api_key: &'a str,
        base_url: Option<&'a str>,
    ) -> Pin<Box<dyn Future<Output = Result<AIResponse, AIError>> + Send + 'a>> {
        Box::pin(self.generate_for_key_with_base_url(request, api_key, base_url))
    }

    fn stream_generate_with_api_key_and_base_url<'a>(
        &'a self,
        request: AIRequest,
        api_key: &'a str,
        base_url: Option<&'a str>,
        cancel_token: &'a StreamCancelToken,
        on_chunk: &'a mut (dyn FnMut(&str) -> bool + Send),
    ) -> Pin<Box<dyn Future<Output = Result<AIResponse, AIError>> + Send + 'a>> {
        Box::pin(self.generate_stream_for_key_with_base_url(
            request,
            api_key,
            base_url,
            cancel_token,
            on_chunk,
        ))
    }

    fn list_models_with_api_key_and_base_url<'a>(
        &'a self,
        api_key: &'a str,
        base_url: Option<&'a str>,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<String>, String>> + Send + 'a>> {
        Box::pin(self.list_models_for_key_with_base_url(api_key, base_url))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_openai_sse_lines() {
        assert_eq!(parse_sse_line("").delta, None);
        assert!(!parse_sse_line("").done);
        assert_eq!(parse_sse_line(": keep-alive").delta, None);

        let hello = parse_sse_line(r#"data: {"choices":[{"delta":{"content":"Hello"}}]}"#);
        assert_eq!(hello.delta.as_deref(), Some("Hello"));
        assert!(!hello.done);

        let empty = parse_sse_line(r#"data: {"choices":[{"delta":{},"finish_reason":"length"}]}"#);
        assert_eq!(empty.delta, None);
        assert_eq!(empty.finish_reason.as_deref(), Some("length"));

        assert!(parse_sse_line("data: [DONE]").done);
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
