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

pub const GEMINI_DEFAULT_BASE_URL: &str = "https://generativelanguage.googleapis.com/v1beta";

pub struct GeminiProvider {
    client: reqwest::Client,
    config: ProviderConfig,
}

impl fmt::Debug for GeminiProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GeminiProvider")
            .field("base_url", &self.config.base_url)
            .field("api_key", &"[REDACTED]")
            .finish()
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GeminiGenerateRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    system_instruction: Option<GeminiInstruction>,
    contents: Vec<GeminiContent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    generation_config: Option<GeminiGenerationConfig>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GeminiGenerationConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    thinking_config: Option<GeminiThinkingConfig>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GeminiThinkingConfig {
    thinking_budget: u32,
}

#[derive(Serialize)]
struct GeminiInstruction {
    parts: Vec<GeminiTextPart>,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
struct GeminiContent {
    role: String,
    parts: Vec<GeminiPart>,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(untagged)]
enum GeminiPart {
    Text {
        text: String,
    },
    InlineData {
        #[serde(rename = "inlineData")]
        inline_data: GeminiInlineData,
    },
}

#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct GeminiInlineData {
    mime_type: String,
    data: String,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
struct GeminiTextPart {
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiGenerateResponse {
    #[serde(default)]
    candidates: Vec<GeminiCandidate>,
    #[serde(default)]
    error: Option<GeminiApiErrorDetail>,
}

#[derive(Deserialize)]
struct GeminiCandidate {
    content: Option<GeminiResponseContent>,
}

#[derive(Deserialize)]
struct GeminiResponseContent {
    #[serde(default)]
    parts: Vec<GeminiResponsePart>,
}

#[derive(Deserialize)]
struct GeminiResponsePart {
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    thought: bool,
}

#[derive(Deserialize)]
struct GeminiApiErrorEnvelope {
    error: GeminiApiErrorDetail,
}

#[derive(Deserialize)]
struct GeminiApiErrorDetail {
    code: Option<u16>,
    message: Option<String>,
}

#[derive(Deserialize)]
struct GeminiModelListResponse {
    #[serde(default)]
    models: Vec<GeminiModelDescriptor>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiModelDescriptor {
    name: String,
    #[serde(default)]
    supported_generation_methods: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
enum GeminiSseOutcome {
    Ignore,
    Delta(String),
    ApiError(AIError),
}

fn sanitize_model_id(raw: &str) -> Result<&str, AIError> {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix("models/").unwrap_or(trimmed);
    if stripped.is_empty()
        || !stripped
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
    {
        return Err(AIError::InvalidRequest { status: 400 });
    }
    Ok(stripped)
}

/// Memisahkan pesan `system` ke `systemInstruction` dan memetakan `assistant` -> `model` sesuai kontrak Gemini API.
#[cfg_attr(not(test), allow(dead_code))]
fn supports_zero_thinking_budget(model: &str) -> bool {
    let lower = model.trim().to_lowercase();
    (lower.contains("gemini-2.5-flash") || lower.contains("gemini-3") && lower.contains("flash"))
        && !lower.contains("thinking")
}

#[cfg(test)]
fn build_gemini_payload(messages: &[AIMessage]) -> Result<GeminiGenerateRequest, AIError> {
    build_gemini_payload_with_options(messages, &[], "", false)
}

fn build_gemini_payload_with_options(
    messages: &[AIMessage],
    attachments: &[AIFileAttachment],
    model: &str,
    fast_mode: bool,
) -> Result<GeminiGenerateRequest, AIError> {
    let mut system_parts: Vec<GeminiTextPart> = Vec::new();
    let mut contents: Vec<GeminiContent> = Vec::new();

    for msg in messages {
        if msg.role == "system" {
            if !msg.content.trim().is_empty() {
                system_parts.push(GeminiTextPart {
                    text: msg.content.clone(),
                });
            }
            continue;
        }

        // Lewati pesan kosong dari riwayat agar tidak meracuni konteks turn Gemini (`{"role":"model","parts":[{"text":""}]}`)
        if msg.content.trim().is_empty() {
            continue;
        }

        let gemini_role = match msg.role.as_str() {
            "assistant" | "model" => "model",
            _ => "user",
        };

        // Gabungkan turn berurutan dengan role sama agar memenuhi aturan alternating role Gemini
        if let Some(last) = contents.last_mut() {
            if last.role == gemini_role {
                last.parts.push(GeminiPart::Text {
                    text: msg.content.clone(),
                });
                continue;
            }
        }

        contents.push(GeminiContent {
            role: gemini_role.to_string(),
            parts: vec![GeminiPart::Text {
                text: msg.content.clone(),
            }],
        });
    }

    if contents.is_empty() {
        return Err(AIError::InvalidRequest { status: 400 });
    }

    // Sisipkan lampiran multimodal (native inlineData untuk gambar & PDF, atau adapted text untuk dokumen lain) ke turn user terakhir
    if !attachments.is_empty() {
        if let Some(last_user) = contents.iter_mut().rev().find(|c| c.role == "user") {
            for att in attachments {
                let is_native_gemini = att.mime_type.starts_with("image/")
                    || att.mime_type.eq_ignore_ascii_case("application/pdf");
                if is_native_gemini {
                    if let Some(b64) = &att.inline_base64 {
                        last_user.parts.push(GeminiPart::InlineData {
                            inline_data: GeminiInlineData {
                                mime_type: att.mime_type.clone(),
                                data: b64.clone(),
                            },
                        });
                        continue;
                    }
                }
                if let Some(text) = &att.adapted_text {
                    last_user
                        .parts
                        .push(GeminiPart::Text { text: text.clone() });
                }
            }
        }
    }

    let system_instruction = if system_parts.is_empty() {
        None
    } else {
        Some(GeminiInstruction {
            parts: system_parts,
        })
    };

    let generation_config = if fast_mode && supports_zero_thinking_budget(model) {
        Some(GeminiGenerationConfig {
            thinking_config: Some(GeminiThinkingConfig { thinking_budget: 0 }),
        })
    } else {
        None
    };

    Ok(GeminiGenerateRequest {
        system_instruction,
        contents,
        generation_config,
    })
}

fn extract_visible_text(resp: GeminiGenerateResponse) -> Option<String> {
    let mut out = String::new();
    if let Some(first) = resp.candidates.into_iter().next() {
        if let Some(content) = first.content {
            for part in content.parts {
                if !part.thought {
                    if let Some(text) = part.text {
                        out.push_str(&text);
                    }
                }
            }
        }
    }

    if out.is_empty() { None } else { Some(out) }
}

fn classify_gemini_status_code(code: u16) -> AIError {
    match code {
        401 | 403 => AIError::Authentication,
        429 => AIError::RateLimited,
        400..=499 => AIError::InvalidRequest { status: code },
        500..=599 => AIError::Server { status: code },
        _ => AIError::Unknown(format!("Gemini HTTP error: {code}")),
    }
}

fn classify_gemini_transport_error(error: reqwest::Error) -> AIError {
    if error.is_timeout() {
        AIError::Timeout
    } else if error.is_connect() || (error.is_body() && !error.is_decode()) {
        AIError::Network
    } else {
        AIError::Unknown("Gemini transport error".to_string())
    }
}

fn parse_gemini_sse_line(line: &str) -> GeminiSseOutcome {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(':') || trimmed.starts_with("event:") {
        return GeminiSseOutcome::Ignore;
    }

    let Some(raw_data) = trimmed.strip_prefix("data:") else {
        return GeminiSseOutcome::Ignore;
    };

    let data = raw_data.trim();
    if data.is_empty() || data == "[DONE]" {
        return GeminiSseOutcome::Ignore;
    }

    match serde_json::from_str::<GeminiGenerateResponse>(data) {
        Ok(parsed) => {
            if let Some(err) = parsed.error {
                let mapped = err
                    .code
                    .map(classify_gemini_status_code)
                    .unwrap_or_else(|| {
                        AIError::Unknown(
                            err.message
                                .unwrap_or_else(|| "Gemini stream error".to_string()),
                        )
                    });
                return GeminiSseOutcome::ApiError(mapped);
            }

            match extract_visible_text(parsed) {
                Some(delta) => GeminiSseOutcome::Delta(delta),
                None => GeminiSseOutcome::Ignore,
            }
        }
        Err(_) => GeminiSseOutcome::Ignore,
    }
}

impl GeminiProvider {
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

    /// Mengambil daftar model aktif dari `GET /v1beta/models` menggunakan header `x-goog-api-key`.
    pub async fn list_models_for_key(&self, api_key: &str) -> Result<Vec<String>, String> {
        let endpoint = format!("{}/models", self.config.base_url.trim_end_matches('/'));

        let response = self
            .client
            .get(&endpoint)
            .header("x-goog-api-key", api_key)
            .timeout(self.config.timeout)
            .send()
            .await
            .map_err(|err| {
                if err.is_timeout() {
                    "Gemini model listing timed out".to_string()
                } else {
                    "Gemini connection failed while listing models".to_string()
                }
            })?;

        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|_| "Failed to read Gemini models response".to_string())?;

        if !status.is_success() {
            let detail = serde_json::from_str::<GeminiApiErrorEnvelope>(&body)
                .ok()
                .and_then(|e| e.error.message)
                .unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
            return Err(format!(
                "Gemini API error ({}): {}",
                status.as_u16(),
                detail
            ));
        }

        let parsed: GeminiModelListResponse = serde_json::from_str(&body)
            .map_err(|_| "Invalid Gemini model list payload".to_string())?;

        let mut models: Vec<String> = parsed
            .models
            .into_iter()
            .filter(|m| {
                m.supported_generation_methods.is_empty()
                    || m.supported_generation_methods
                        .iter()
                        .any(|method| method == "generateContent")
            })
            .map(|m| {
                m.name
                    .strip_prefix("models/")
                    .unwrap_or(&m.name)
                    .to_string()
            })
            .filter(|id| !id.is_empty())
            .collect();

        models.sort();
        models.dedup();
        Ok(models)
    }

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

        let model_id = sanitize_model_id(&request.model)?.to_string();
        let payload =
            build_gemini_payload_with_options(
                &request.messages,
                &request.attachments,
                &request.model,
                request.fast_mode,
            )?;

        let endpoint = format!(
            "{}/models/{}:streamGenerateContent?alt=sse",
            self.config.base_url.trim_end_matches('/'),
            model_id
        );

        let send_result = await_or_cancel(
            self.client
                .post(&endpoint)
                .header("x-goog-api-key", api_key)
                .timeout(self.config.timeout)
                .json(&payload)
                .send(),
            cancel_token,
        )
        .await;

        let mut response = match send_result {
            Some(Ok(resp)) => resp,
            Some(Err(err)) => return Err(classify_gemini_transport_error(err)),
            None => return Err(AIError::Cancelled),
        };

        let status = response.status();
        if !status.is_success() {
            return Err(classify_gemini_status_code(status.as_u16()));
        }

        let mut buffer = String::new();
        let mut full_content = String::new();

        loop {
            let chunk_result = await_or_cancel(response.chunk(), cancel_token).await;
            let chunk = match chunk_result {
                Some(Ok(Some(bytes))) => bytes,
                Some(Ok(None)) => break,
                Some(Err(err)) => return Err(classify_gemini_transport_error(err)),
                None => return Err(AIError::Cancelled),
            };

            buffer.push_str(&String::from_utf8_lossy(&chunk));

            while let Some(newline_idx) = buffer.find('\n') {
                let line = buffer[..newline_idx].to_string();
                buffer.drain(..=newline_idx);

                match parse_gemini_sse_line(&line) {
                    GeminiSseOutcome::Delta(delta) => {
                        full_content.push_str(&delta);
                        if !on_chunk(&delta) || cancel_token.is_cancelled() {
                            return Err(AIError::Cancelled);
                        }
                    }
                    GeminiSseOutcome::ApiError(err) => return Err(err),
                    GeminiSseOutcome::Ignore => {}
                }
            }
        }

        if !buffer.trim().is_empty() {
            match parse_gemini_sse_line(&buffer) {
                GeminiSseOutcome::Delta(delta) => {
                    full_content.push_str(&delta);
                    if !on_chunk(&delta) || cancel_token.is_cancelled() {
                        return Err(AIError::Cancelled);
                    }
                }
                GeminiSseOutcome::ApiError(err) => return Err(err),
                GeminiSseOutcome::Ignore => {}
            }
        }

        if full_content.is_empty() {
            return Err(AIError::Unknown(
                "Gemini returned an empty stream".to_string(),
            ));
        }

        Ok(AIResponse::new(
            full_content,
            model_id,
            StreamProvider::name(self),
        ))
    }
}

impl GeminiProvider {
    pub async fn generate_for_key(
        &self,
        request: AIRequest,
        api_key: &str,
    ) -> Result<AIResponse, AIError> {
        let model_id = sanitize_model_id(&request.model)?.to_string();
        let payload =
            build_gemini_payload_with_options(
                &request.messages,
                &request.attachments,
                &request.model,
                request.fast_mode,
            )?;

        let endpoint = format!(
            "{}/models/{}:generateContent",
            self.config.base_url.trim_end_matches('/'),
            model_id
        );

        let response = self
            .client
            .post(&endpoint)
            .header("x-goog-api-key", api_key)
            .timeout(self.config.timeout)
            .json(&payload)
            .send()
            .await
            .map_err(classify_gemini_transport_error)?;

        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(classify_gemini_transport_error)?;

        if !status.is_success() {
            return Err(classify_gemini_status_code(status.as_u16()));
        }

        let parsed: GeminiGenerateResponse = serde_json::from_str(&body)
            .map_err(|_| AIError::Unknown("Invalid Gemini response JSON".to_string()))?;

        if let Some(err) = parsed.error {
            return Err(err
                .code
                .map(classify_gemini_status_code)
                .unwrap_or_else(|| AIError::Unknown("Gemini API error".to_string())));
        }

        let content = extract_visible_text(parsed)
            .ok_or_else(|| AIError::Unknown("Gemini returned no text content".to_string()))?;

        Ok(AIResponse::new(content, model_id, AIProvider::name(self)))
    }
}

impl AIProvider for GeminiProvider {
    fn name(&self) -> &str {
        "Google Gemini"
    }

    fn generate(
        &self,
        request: AIRequest,
    ) -> Pin<Box<dyn Future<Output = Result<AIResponse, AIError>> + Send + '_>> {
        Box::pin(async move { self.generate_for_key(request, &self.config.api_key).await })
    }
}

impl StreamProvider for GeminiProvider {
    fn name(&self) -> &str {
        "Google Gemini"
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

impl VariantCapableProvider for GeminiProvider {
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
            model: "gemini-3.8-flash".to_string(),
            messages: vec![
                AIMessage {
                    role: "system".to_string(),
                    content: "You are AERA.".to_string(),
                },
                AIMessage {
                    role: "user".to_string(),
                    content: "First question".to_string(),
                },
                AIMessage {
                    role: "assistant".to_string(),
                    content: "First answer".to_string(),
                },
                AIMessage {
                    role: "user".to_string(),
                    content: "Follow up".to_string(),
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
        format!("http://{}/v1beta", addr)
    }

    #[test]
    fn debug_redacts_api_key_and_maps_system_and_model_roles() {
        let provider = GeminiProvider::new(ProviderConfig::new(
            GEMINI_DEFAULT_BASE_URL,
            "AIzaSySecretKeyValue",
        ));
        let debug_str = format!("{provider:?}");
        assert!(!debug_str.contains("AIzaSySecretKeyValue"));
        assert!(debug_str.contains("[REDACTED]"));

        let payload = build_gemini_payload(&sample_request().messages).unwrap();
        assert!(payload.system_instruction.is_some());
        assert_eq!(payload.contents.len(), 3);
        assert_eq!(payload.contents[0].role, "user");
        assert_eq!(payload.contents[1].role, "model");
        assert_eq!(payload.contents[2].role, "user");
    }

    #[test]
    fn standard_generate_uses_x_goog_api_key_and_filters_thought_parts() {
        let base_url = spawn_mock_http_server(|req_text, mut stream| {
            let lower = req_text.to_lowercase();
            assert!(req_text.starts_with("POST /v1beta/models/gemini-3.8-flash:generateContent "));
            assert!(lower.contains("x-goog-api-key: gem-test-key"));
            assert!(!req_text.contains("gem-test-key ") || lower.contains("x-goog-api-key"));
            assert!(req_text.contains("\"systemInstruction\""));

            let body = r#"{"candidates":[{"content":{"role":"model","parts":[{"text":"internal thinking","thought":true},{"text":"Visible Gemini reply"}]}}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        });

        let provider = GeminiProvider::new(ProviderConfig::new(base_url, "gem-test-key"));
        let res = runtime()
            .block_on(provider.generate(sample_request()))
            .unwrap();
        assert_eq!(res.content, "Visible Gemini reply");
        assert_eq!(res.provider, "Google Gemini");
        assert_eq!(res.model, "gemini-3.8-flash");
    }

    #[test]
    fn streaming_uses_alt_sse_and_delivers_incremental_chunks() {
        let base_url = spawn_mock_http_server(|req_text, mut stream| {
            assert!(req_text.starts_with(
                "POST /v1beta/models/gemini-3.8-flash:streamGenerateContent?alt=sse "
            ));
            let sse = concat!(
                "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Halo \"}]}}]}\n\n",
                "data: {broken-json}\n\n",
                "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"dari Gemini!\"}]}}]}\n\n"
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                sse.len(),
                sse
            );
            let _ = stream.write_all(resp.as_bytes());
        });

        let provider = GeminiProvider::new(ProviderConfig::new(base_url, "gem-key"));
        let token = StreamCancelToken::new();
        let mut chunks = Vec::new();
        let res = runtime()
            .block_on(provider.generate_stream(sample_request(), &token, |delta| {
                chunks.push(delta.to_string());
                true
            }))
            .unwrap();

        assert_eq!(chunks, vec!["Halo ", "dari Gemini!"]);
        assert_eq!(res.content, "Halo dari Gemini!");
    }

    #[test]
    fn cancellation_and_errors_and_timeouts_map_cleanly() {
        // Pre-cancelled token never hits network
        let token = StreamCancelToken::new();
        token.cancel();
        let provider = GeminiProvider::new(ProviderConfig::new("http://127.0.0.1:9", "gem-key"));
        let err = runtime()
            .block_on(provider.generate_stream(sample_request(), &token, |_| true))
            .unwrap_err();
        assert_eq!(err, AIError::Cancelled);

        for (status_line, expected) in [
            ("403 Forbidden", AIError::Authentication),
            ("400 Bad Request", AIError::InvalidRequest { status: 400 }),
            ("429 Too Many Requests", AIError::RateLimited),
            ("502 Bad Gateway", AIError::Server { status: 502 }),
        ] {
            let base_url = spawn_mock_http_server(move |_req, mut stream| {
                let body = r#"{"error":{"code":400,"message":"err"}}"#;
                let resp = format!(
                    "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    status_line,
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
            });
            let p = GeminiProvider::new(ProviderConfig::new(base_url, "gem-key"));
            assert_eq!(
                runtime()
                    .block_on(p.generate(sample_request()))
                    .unwrap_err(),
                expected
            );
        }

        // Timeout
        let slow_url = spawn_mock_http_server(|_req, _stream| {
            std::thread::sleep(Duration::from_millis(200));
        });
        let p = GeminiProvider::new(
            ProviderConfig::new(slow_url, "gem-key").with_timeout(Duration::from_millis(35)),
        );
        assert_eq!(
            runtime()
                .block_on(p.generate(sample_request()))
                .unwrap_err(),
            AIError::Timeout
        );
    }

    #[test]
    fn lists_only_generation_capable_models_and_strips_models_prefix() {
        let base_url = spawn_mock_http_server(|req_text, mut stream| {
            assert!(req_text.starts_with("GET /v1beta/models "));
            let body = r#"{"models":[
                {"name":"models/gemini-3.8-flash","supportedGenerationMethods":["generateContent","countTokens"]},
                {"name":"models/text-embedding-004","supportedGenerationMethods":["embedContent"]},
                {"name":"models/gemini-3.5-flash-lite","supportedGenerationMethods":["generateContent"]}
            ]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        });

        let provider = GeminiProvider::new(ProviderConfig::new(base_url, "gem-key"));
        let models = runtime().block_on(provider.list_models()).unwrap();
        assert_eq!(
            models,
            vec![
                "gemini-3.5-flash-lite".to_string(),
                "gemini-3.8-flash".to_string()
            ]
        );
    }
}
