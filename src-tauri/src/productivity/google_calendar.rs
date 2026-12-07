use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration as StdDuration, Instant};

use chrono::{Duration, Utc};
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::security::CredentialStore;

pub const GOOGLE_OAUTH_CLIENT_SECRET_REF: &str = "oauth_client:google_calendar";
pub const GOOGLE_AUTH_ENDPOINT: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const GOOGLE_TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";
pub const GOOGLE_USERINFO_ENDPOINT: &str = "https://www.googleapis.com/oauth2/v2/userinfo";
pub const GOOGLE_CALENDAR_API_BASE: &str = "https://www.googleapis.com/calendar/v3";
pub const GOOGLE_CALENDAR_SCOPE: &str =
    "https://www.googleapis.com/auth/calendar https://www.googleapis.com/auth/userinfo.email";
pub const DEFAULT_GOOGLE_REDIRECT_URI: &str = "http://127.0.0.1:43821/oauth/google/callback";
pub const GOOGLE_LOOPBACK_CALLBACK_PATH: &str = "/oauth/google/callback";
pub const GOOGLE_OAUTH_TIMEOUT_SECS: u64 = 180;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleOAuthClientConfig {
    pub client_id: String,
    pub client_secret: Option<String>,
    pub redirect_uri: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleOAuthClientStatus {
    pub configured: bool,
    pub source: String, // "custom" | "built_in" | "none"
    pub has_built_in: bool,
    pub redirect_uri: String,
    pub has_client_secret: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleAccountProfile {
    pub email: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleOAuthCallbackOutcome {
    pub code: String,
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleOAuthFlowEvent {
    pub ok: bool,
    pub cancelled: bool,
    pub account_email: Option<String>,
    pub connection_id: Option<String>,
    pub imported: usize,
    pub updated: usize,
    pub exported: usize,
    pub error: Option<String>,
}

/// Manages active loopback OAuth listener cancellation so starting a new login
/// or clicking Cancel immediately frees the local port and aborts cleanly.
pub struct GoogleOAuthFlowManager {
    active_cancel: Mutex<Option<Arc<AtomicBool>>>,
}

impl Default for GoogleOAuthFlowManager {
    fn default() -> Self {
        Self::new()
    }
}

impl GoogleOAuthFlowManager {
    pub fn new() -> Self {
        Self {
            active_cancel: Mutex::new(None),
        }
    }

    pub fn begin_flow(&self) -> Arc<AtomicBool> {
        let token = Arc::new(AtomicBool::new(false));
        if let Ok(mut guard) = self.active_cancel.lock() {
            if let Some(prev) = guard.take() {
                prev.store(true, Ordering::SeqCst);
            }
            *guard = Some(token.clone());
        }
        token
    }

    pub fn cancel_active(&self) -> bool {
        if let Ok(mut guard) = self.active_cancel.lock() {
            if let Some(prev) = guard.take() {
                prev.store(true, Ordering::SeqCst);
                return true;
            }
        }
        false
    }

    pub fn finish_flow(&self, token: &Arc<AtomicBool>) {
        if let Ok(mut guard) = self.active_cancel.lock() {
            if let Some(active) = guard.as_ref() {
                if Arc::ptr_eq(active, token) {
                    *guard = None;
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleTokenBundle {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: String,
    pub scope: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleAuthSession {
    pub auth_url: String,
    pub state: String,
    pub code_verifier: String,
    pub redirect_uri: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleCalendarListItem {
    pub id: String,
    pub summary: String,
    pub background_color: Option<String>,
    pub access_role: String,
    pub primary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleEventItem {
    pub id: String,
    pub status: String,
    pub summary: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub start_at: String,
    pub end_at: String,
    pub all_day: bool,
    pub timezone: String,
    pub etag: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleEventsPage {
    pub events: Vec<GoogleEventItem>,
    pub next_sync_token: Option<String>,
    pub full_resync_required: bool,
}

pub fn token_secret_ref(connection_id: &str) -> String {
    format!("oauth_token:google:{connection_id}")
}

fn base64url_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((bytes.len() * 4).div_ceil(3));
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        }
    }
    out
}

fn url_encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn url_decode_component(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn read_dotenv_var(path: &Path, target_key: &str) -> Option<String> {
    let content = std::fs::read_to_string(path).ok()?;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        if k.trim() == target_key {
            let unquoted = v
                .trim()
                .trim_matches('"')
                .trim_matches('\'')
                .trim()
                .to_string();
            if !unquoted.is_empty() {
                return Some(unquoted);
            }
        }
    }
    None
}

fn read_builtin_env_var(key: &str, compile_time: Option<&'static str>) -> Option<String> {
    if let Ok(val) = std::env::var(key) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Some(val) = compile_time {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    // Also check local .env during development (cwd or parent workspace root)
    if let Ok(cwd) = std::env::current_dir() {
        for candidate in [cwd.join(".env"), cwd.join("..").join(".env")] {
            if let Some(val) = read_dotenv_var(&candidate, key) {
                return Some(val);
            }
        }
    }
    None
}

pub fn get_builtin_client_config() -> Option<GoogleOAuthClientConfig> {
    let client_id = read_builtin_env_var(
        "AERA_GOOGLE_CLIENT_ID",
        option_env!("AERA_GOOGLE_CLIENT_ID"),
    )?;
    let client_secret = read_builtin_env_var(
        "AERA_GOOGLE_CLIENT_SECRET",
        option_env!("AERA_GOOGLE_CLIENT_SECRET"),
    );
    Some(GoogleOAuthClientConfig {
        client_id,
        client_secret,
        redirect_uri: DEFAULT_GOOGLE_REDIRECT_URI.to_string(),
    })
}

pub fn save_client_config(
    store: &dyn CredentialStore,
    client_id: &str,
    client_secret: Option<&str>,
    redirect_uri: Option<&str>,
) -> Result<GoogleOAuthClientStatus, String> {
    let cid = client_id.trim();
    if cid.is_empty() {
        return Err("Google OAuth Client ID cannot be empty.".to_string());
    }
    let redirect = redirect_uri
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_GOOGLE_REDIRECT_URI)
        .to_string();
    let cfg = GoogleOAuthClientConfig {
        client_id: cid.to_string(),
        client_secret: client_secret
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        redirect_uri: redirect.clone(),
    };
    let encoded = serde_json::to_string(&cfg).map_err(|e| e.to_string())?;
    store.save_secret(GOOGLE_OAUTH_CLIENT_SECRET_REF, &encoded)?;
    get_client_status(store)
}

pub fn clear_custom_client_config(
    store: &dyn CredentialStore,
) -> Result<GoogleOAuthClientStatus, String> {
    let _ = store.delete_secret(GOOGLE_OAUTH_CLIENT_SECRET_REF);
    get_client_status(store)
}

pub fn get_custom_client_config(
    store: &dyn CredentialStore,
) -> Result<Option<GoogleOAuthClientConfig>, String> {
    let Some(raw) = store.get_secret(GOOGLE_OAUTH_CLIENT_SECRET_REF)? else {
        return Ok(None);
    };
    serde_json::from_str::<GoogleOAuthClientConfig>(&raw)
        .map(Some)
        .map_err(|_| "Corrupted Google OAuth client configuration in vault.".to_string())
}

/// Resolves the effective Google OAuth client configuration:
/// custom vault override first, otherwise built-in `AERA_GOOGLE_CLIENT_ID`.
pub fn get_client_config(
    store: &dyn CredentialStore,
) -> Result<Option<GoogleOAuthClientConfig>, String> {
    if let Some(custom) = get_custom_client_config(store)? {
        return Ok(Some(custom));
    }
    Ok(get_builtin_client_config())
}

pub fn get_client_status(store: &dyn CredentialStore) -> Result<GoogleOAuthClientStatus, String> {
    let builtin = get_builtin_client_config();
    let has_built_in = builtin.is_some();
    if let Some(cfg) = get_custom_client_config(store)? {
        return Ok(GoogleOAuthClientStatus {
            configured: true,
            source: "custom".to_string(),
            has_built_in,
            redirect_uri: cfg.redirect_uri,
            has_client_secret: cfg.client_secret.is_some(),
        });
    }
    if let Some(cfg) = builtin {
        return Ok(GoogleOAuthClientStatus {
            configured: true,
            source: "built_in".to_string(),
            has_built_in: true,
            redirect_uri: cfg.redirect_uri,
            has_client_secret: cfg.client_secret.is_some(),
        });
    }
    Ok(GoogleOAuthClientStatus {
        configured: false,
        source: "none".to_string(),
        has_built_in: false,
        redirect_uri: DEFAULT_GOOGLE_REDIRECT_URI.to_string(),
        has_client_secret: false,
    })
}

/// Extracts a custom loopback port if the user explicitly configured a non-default
/// `http://127.0.0.1:<port>/...` redirect URI; otherwise returns `None` (use dynamic port `:0`).
pub fn extract_custom_loopback_port(
    custom_cfg: Option<&GoogleOAuthClientConfig>,
) -> Option<(u16, String)> {
    let cfg = custom_cfg?;
    let trimmed = cfg.redirect_uri.trim();
    if trimmed.is_empty() || trimmed == DEFAULT_GOOGLE_REDIRECT_URI {
        return None;
    }
    let parsed = reqwest::Url::parse(trimmed).ok()?;
    let host = parsed.host_str()?;
    if host != "127.0.0.1" && host != "localhost" {
        return None;
    }
    let port = parsed.port()?;
    let path = if parsed.path().is_empty() || parsed.path() == "/" {
        GOOGLE_LOOPBACK_CALLBACK_PATH.to_string()
    } else {
        parsed.path().to_string()
    };
    Some((port, path))
}

/// Binds a local loopback `TcpListener` for Google OAuth PKCE redirect.
/// Uses dynamic port `127.0.0.1:0` by default (official Google Desktop OAuth standard),
/// or honors an explicitly configured custom loopback port from Advanced settings.
pub fn bind_loopback_listener(
    store: &dyn CredentialStore,
) -> Result<(TcpListener, String), String> {
    let custom_cfg = get_custom_client_config(store)?;
    if let Some((port, path)) = extract_custom_loopback_port(custom_cfg.as_ref()) {
        if let Ok(listener) = TcpListener::bind(("127.0.0.1", port)) {
            let redirect_uri = format!("http://127.0.0.1:{port}{path}");
            return Ok((listener, redirect_uri));
        }
    }

    let listener = TcpListener::bind(("127.0.0.1", 0))
        .map_err(|e| format!("Failed to bind local OAuth callback listener: {e}"))?;
    let local_port = listener
        .local_addr()
        .map_err(|e| format!("Failed to read local callback port: {e}"))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{local_port}{GOOGLE_LOOPBACK_CALLBACK_PATH}");
    Ok((listener, redirect_uri))
}

/// Parses an incoming HTTP request line (e.g. `GET /oauth/google/callback?code=...&state=... HTTP/1.1`)
/// and validates the OAuth CSRF `state` token.
pub fn parse_oauth_callback_request(
    raw_http: &str,
    expected_state: &str,
) -> Result<GoogleOAuthCallbackOutcome, String> {
    let first_line = raw_http
        .lines()
        .next()
        .ok_or_else(|| "Empty HTTP callback request.".to_string())?;
    let target = first_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| "Malformed HTTP callback request line.".to_string())?;

    let (_, query) = target
        .split_once('?')
        .ok_or_else(|| "OAuth callback URL is missing query parameters.".to_string())?;

    let mut code: Option<String> = None;
    let mut state: Option<String> = None;
    let mut error: Option<String> = None;
    let mut error_desc: Option<String> = None;

    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let val = url_decode_component(v);
        match k {
            "code" => code = Some(val),
            "state" => state = Some(val),
            "error" => error = Some(val),
            "error_description" => error_desc = Some(val),
            _ => {}
        }
    }

    if let Some(err) = error {
        let detail = error_desc
            .filter(|s| !s.is_empty())
            .map(|d| format!("{err}: {d}"))
            .unwrap_or(err);
        return Err(format!("Google sign-in was not completed ({detail})."));
    }

    let returned_state =
        state.ok_or_else(|| "OAuth callback missing state parameter.".to_string())?;
    if returned_state != expected_state {
        return Err("OAuth security state mismatch. Please try signing in again.".to_string());
    }

    let auth_code = code
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "OAuth callback missing authorization code.".to_string())?;

    Ok(GoogleOAuthCallbackOutcome {
        code: auth_code,
        state: returned_state,
    })
}

fn build_callback_html_response(success: bool, headline: &str, detail: &str) -> String {
    let accent = if success { "#65d6a4" } else { "#ff7d8d" };
    let icon = if success { "✓" } else { "!" };
    let status_line = if success {
        "HTTP/1.1 200 OK"
    } else {
        "HTTP/1.1 400 Bad Request"
    };
    let body = format!(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"/>\
         <title>AERA · Google Calendar</title>\
         <style>body{{margin:0;min-height:100vh;display:grid;place-items:center;background:linear-gradient(160deg,#0a101d,#0f182b);color:#edf2fa;font-family:-apple-system,BlinkMacSystemFont,'SF Pro Display',sans-serif;}}\
         .card{{max-width:420px;padding:32px;border-radius:18px;border:1px solid rgba(180,198,225,0.16);background:rgba(20,31,52,0.88);text-align:center;box-shadow:0 20px 50px rgba(0,0,0,0.4);}}\
         .badge{{width:48px;height:48px;margin:0 auto 16px;border-radius:14px;display:grid;place-items:center;font-size:22px;font-weight:700;color:#0a101d;background:{accent};}}\
         h1{{margin:0 0 8px;font-size:20px;}}p{{margin:0;color:#a0aec2;font-size:13.5px;line-height:1.6;}}</style></head>\
         <body><div class=\"card\"><div class=\"badge\">{icon}</div><h1>{headline}</h1><p>{detail}</p></div>\
         <script>setTimeout(function(){{try{{window.close();}}catch(e){{}}}},2200);</script></body></html>"
    );
    format!(
        "{status_line}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    )
}

/// Waits asynchronously for the Google OAuth browser redirect on `listener`,
/// honoring both cancellation and a 3-minute timeout.
pub async fn wait_for_loopback_callback(
    listener: TcpListener,
    expected_state: String,
    cancel_flag: Arc<AtomicBool>,
    timeout_secs: u64,
) -> Result<GoogleOAuthCallbackOutcome, String> {
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("Failed configuring OAuth callback listener: {e}"))?;

    let deadline = Instant::now() + StdDuration::from_secs(timeout_secs);

    loop {
        if cancel_flag.load(Ordering::SeqCst) {
            return Err("Google sign-in was cancelled.".to_string());
        }
        if Instant::now() >= deadline {
            return Err("Google sign-in timed out after 3 minutes. Please try again.".to_string());
        }

        match listener.accept() {
            Ok((mut stream, _addr)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(StdDuration::from_secs(5)));
                let mut buf = [0u8; 8192];
                let n = stream.read(&mut buf).unwrap_or(0);
                let raw_req = String::from_utf8_lossy(&buf[..n]);

                // Ignore browser favicon probes without consuming the callback
                if raw_req.starts_with("GET /favicon.ico") {
                    let _ = stream.write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    continue;
                }

                match parse_oauth_callback_request(&raw_req, &expected_state) {
                    Ok(outcome) => {
                        let resp = build_callback_html_response(
                            true,
                            "Google Calendar Connected",
                            "AERA is finishing sync in the background. You can close this browser tab and return to AERA.",
                        );
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();
                        return Ok(outcome);
                    }
                    Err(err) => {
                        let resp = build_callback_html_response(
                            false,
                            "Google Sign-In Not Completed",
                            &err,
                        );
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();
                        return Err(err);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                tokio::time::sleep(StdDuration::from_millis(100)).await;
            }
            Err(e) => {
                return Err(format!("OAuth callback listener error: {e}"));
            }
        }
    }
}

pub fn build_pkce_auth_session(store: &dyn CredentialStore) -> Result<GoogleAuthSession, String> {
    build_pkce_auth_session_with_redirect(store, None)
}

pub fn build_pkce_auth_session_with_redirect(
    store: &dyn CredentialStore,
    override_redirect_uri: Option<&str>,
) -> Result<GoogleAuthSession, String> {
    let cfg = get_client_config(store)?.ok_or_else(|| {
        "Google OAuth Client ID is not configured yet. Set AERA_GOOGLE_CLIENT_ID or add your Desktop Client ID in Advanced settings first."
            .to_string()
    })?;
    let redirect_uri = override_redirect_uri
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&cfg.redirect_uri)
        .to_string();

    let rng = SystemRandom::new();
    let mut verifier_bytes = [0u8; 32];
    let mut state_bytes = [0u8; 16];
    rng.fill(&mut verifier_bytes)
        .map_err(|_| "Failed to generate PKCE verifier".to_string())?;
    rng.fill(&mut state_bytes)
        .map_err(|_| "Failed to generate OAuth state".to_string())?;

    let code_verifier = base64url_encode(&verifier_bytes);
    let challenge_digest = digest(&SHA256, code_verifier.as_bytes());
    let code_challenge = base64url_encode(challenge_digest.as_ref());
    let state = base64url_encode(&state_bytes);

    let auth_url = format!(
        "{GOOGLE_AUTH_ENDPOINT}?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent&code_challenge={}&code_challenge_method=S256&state={}",
        url_encode_component(&cfg.client_id),
        url_encode_component(&redirect_uri),
        url_encode_component(GOOGLE_CALENDAR_SCOPE),
        url_encode_component(&code_challenge),
        url_encode_component(&state),
    );

    Ok(GoogleAuthSession {
        auth_url,
        state,
        code_verifier,
        redirect_uri,
    })
}

pub async fn fetch_google_account_profile(
    client: &reqwest::Client,
    access_token: &str,
) -> Result<GoogleAccountProfile, String> {
    let resp = client
        .get(GOOGLE_USERINFO_ENDPOINT)
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|_| "Network error while fetching Google account profile.".to_string())?;
    if !resp.status().is_success() {
        return Err(format!(
            "Failed to fetch Google account email (HTTP {}).",
            resp.status().as_u16()
        ));
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|_| "Invalid Google userinfo response.".to_string())?;
    let email = body
        .get("email")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Google userinfo response missing email.".to_string())?
        .to_string();
    let name = body
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Ok(GoogleAccountProfile { email, name })
}

#[allow(dead_code)]
pub async fn exchange_auth_code(
    client: &reqwest::Client,
    store: &dyn CredentialStore,
    connection_id: &str,
    code: &str,
    code_verifier: &str,
) -> Result<GoogleTokenBundle, String> {
    exchange_auth_code_with_redirect(client, store, connection_id, code, code_verifier, None).await
}

pub fn save_token_bundle(
    store: &dyn CredentialStore,
    connection_id: &str,
    bundle: &GoogleTokenBundle,
) -> Result<(), String> {
    let encoded = serde_json::to_string(bundle).map_err(|e| e.to_string())?;
    store.save_secret(&token_secret_ref(connection_id), &encoded)
}

pub async fn exchange_auth_code_for_bundle(
    client: &reqwest::Client,
    store: &dyn CredentialStore,
    code: &str,
    code_verifier: &str,
    override_redirect_uri: Option<&str>,
) -> Result<GoogleTokenBundle, String> {
    let cfg = get_client_config(store)?
        .ok_or_else(|| "Google OAuth client configuration missing.".to_string())?;
    let redirect_uri = override_redirect_uri
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&cfg.redirect_uri)
        .to_string();

    let mut form: Vec<(&str, String)> = vec![
        ("grant_type", "authorization_code".to_string()),
        ("code", code.trim().to_string()),
        ("client_id", cfg.client_id.clone()),
        ("redirect_uri", redirect_uri),
        ("code_verifier", code_verifier.trim().to_string()),
    ];
    if let Some(secret) = &cfg.client_secret {
        form.push(("client_secret", secret.clone()));
    }

    let resp = client
        .post(GOOGLE_TOKEN_ENDPOINT)
        .form(&form)
        .send()
        .await
        .map_err(|_| "Network error while exchanging Google OAuth code.".to_string())?;

    if !resp.status().is_success() {
        let status_code = resp.status().as_u16();
        let err_body = resp.text().await.unwrap_or_default();
        let detail = serde_json::from_str::<Value>(&err_body)
            .ok()
            .and_then(|v| {
                v.get("error_description")
                    .or_else(|| v.get("error"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default();
        return Err(if detail.is_empty() {
            format!("Google OAuth token exchange failed (HTTP {status_code}).")
        } else {
            format!("Google OAuth token exchange failed (HTTP {status_code}): {detail}")
        });
    }

    let body: Value = resp
        .json()
        .await
        .map_err(|_| "Invalid Google OAuth token response.".to_string())?;
    let access_token = body
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or_else(|| "Google OAuth response missing access_token.".to_string())?
        .to_string();
    let refresh_token = body
        .get("refresh_token")
        .and_then(Value::as_str)
        .map(str::to_string);
    let expires_in = body
        .get("expires_in")
        .and_then(Value::as_i64)
        .unwrap_or(3600);
    let scope = body
        .get("scope")
        .and_then(Value::as_str)
        .map(str::to_string);

    Ok(GoogleTokenBundle {
        access_token,
        refresh_token,
        expires_at: (Utc::now() + Duration::seconds(expires_in.saturating_sub(60))).to_rfc3339(),
        scope,
    })
}

pub async fn exchange_auth_code_with_redirect(
    client: &reqwest::Client,
    store: &dyn CredentialStore,
    connection_id: &str,
    code: &str,
    code_verifier: &str,
    override_redirect_uri: Option<&str>,
) -> Result<GoogleTokenBundle, String> {
    let bundle =
        exchange_auth_code_for_bundle(client, store, code, code_verifier, override_redirect_uri)
            .await?;
    save_token_bundle(store, connection_id, &bundle)?;
    Ok(bundle)
}

pub async fn get_valid_access_token(
    client: &reqwest::Client,
    store: &dyn CredentialStore,
    connection_id: &str,
) -> Result<String, String> {
    let secret_key = token_secret_ref(connection_id);
    let raw = store.get_secret(&secret_key)?.ok_or_else(|| {
        "Google Calendar account is not authorized. Please connect or reconnect Google Calendar."
            .to_string()
    })?;
    let mut bundle: GoogleTokenBundle = serde_json::from_str(&raw)
        .map_err(|_| "Stored Google OAuth token payload is corrupted.".to_string())?;

    let needs_refresh = chrono::DateTime::parse_from_rfc3339(&bundle.expires_at)
        .map(|dt| dt.with_timezone(&Utc) <= Utc::now())
        .unwrap_or(true);

    if !needs_refresh {
        return Ok(bundle.access_token);
    }

    let refresh_token = bundle.refresh_token.clone().ok_or_else(|| {
        "Google OAuth access token expired and no refresh token is available. Reconnect Google Calendar."
            .to_string()
    })?;
    let cfg = get_client_config(store)?
        .ok_or_else(|| "Google OAuth client configuration missing.".to_string())?;

    let mut form: Vec<(&str, String)> = vec![
        ("grant_type", "refresh_token".to_string()),
        ("refresh_token", refresh_token),
        ("client_id", cfg.client_id.clone()),
    ];
    if let Some(secret) = &cfg.client_secret {
        form.push(("client_secret", secret.clone()));
    }

    let resp = client
        .post(GOOGLE_TOKEN_ENDPOINT)
        .form(&form)
        .send()
        .await
        .map_err(|_| "Network error while refreshing Google OAuth token.".to_string())?;

    if !resp.status().is_success() {
        return Err(format!(
            "Google OAuth token refresh failed (HTTP {}). Reconnect account.",
            resp.status().as_u16()
        ));
    }

    let body: Value = resp
        .json()
        .await
        .map_err(|_| "Invalid Google OAuth refresh response.".to_string())?;
    let new_access = body
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or_else(|| "Google OAuth refresh response missing access_token.".to_string())?
        .to_string();
    let expires_in = body
        .get("expires_in")
        .and_then(Value::as_i64)
        .unwrap_or(3600);

    bundle.access_token = new_access.clone();
    bundle.expires_at =
        (Utc::now() + Duration::seconds(expires_in.saturating_sub(60))).to_rfc3339();
    let encoded = serde_json::to_string(&bundle).map_err(|e| e.to_string())?;
    store.save_secret(&secret_key, &encoded)?;

    Ok(new_access)
}

pub async fn discover_calendars(
    client: &reqwest::Client,
    access_token: &str,
) -> Result<Vec<GoogleCalendarListItem>, String> {
    let url = format!("{GOOGLE_CALENDAR_API_BASE}/users/me/calendarList");
    let resp = client
        .get(&url)
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|_| "Network error fetching Google calendar list.".to_string())?;
    if !resp.status().is_success() {
        return Err(format!(
            "Google Calendar API rejected calendarList request (HTTP {}).",
            resp.status().as_u16()
        ));
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|_| "Invalid Google calendarList JSON.".to_string())?;
    let items = body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut out = Vec::new();
    for item in items {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        let summary = item
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("Google Calendar")
            .to_string();
        let background_color = item
            .get("backgroundColor")
            .and_then(Value::as_str)
            .map(str::to_string);
        let access_role = item
            .get("accessRole")
            .and_then(Value::as_str)
            .unwrap_or("reader")
            .to_string();
        let primary = item
            .get("primary")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        out.push(GoogleCalendarListItem {
            id: id.to_string(),
            summary,
            background_color,
            access_role,
            primary,
        });
    }
    Ok(out)
}

pub async fn fetch_events_incremental(
    client: &reqwest::Client,
    access_token: &str,
    google_calendar_id: &str,
    sync_token: Option<&str>,
    time_min: &str,
    time_max: &str,
) -> Result<GoogleEventsPage, String> {
    let encoded_cal = url_encode_component(google_calendar_id);
    let url = if let Some(token) = sync_token.filter(|s| !s.trim().is_empty()) {
        format!(
            "{GOOGLE_CALENDAR_API_BASE}/calendars/{encoded_cal}/events?singleEvents=true&syncToken={}",
            url_encode_component(token)
        )
    } else {
        format!(
            "{GOOGLE_CALENDAR_API_BASE}/calendars/{encoded_cal}/events?singleEvents=true&timeMin={}&timeMax={}&maxResults=250",
            url_encode_component(time_min),
            url_encode_component(time_max),
        )
    };

    let resp = client
        .get(&url)
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|_| "Network error fetching Google Calendar events.".to_string())?;

    if resp.status().as_u16() == 410 {
        return Ok(GoogleEventsPage {
            events: Vec::new(),
            next_sync_token: None,
            full_resync_required: true,
        });
    }

    if !resp.status().is_success() {
        return Err(format!(
            "Google Calendar API failed to list events (HTTP {}).",
            resp.status().as_u16()
        ));
    }

    let body: Value = resp
        .json()
        .await
        .map_err(|_| "Invalid Google Calendar events JSON.".to_string())?;

    let next_sync_token = body
        .get("nextSyncToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    let items = body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut events = Vec::new();
    for item in items {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        let status = item
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("confirmed")
            .to_string();
        let summary = item
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("Untitled Event")
            .to_string();
        let description = item
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_string);
        let location = item
            .get("location")
            .and_then(Value::as_str)
            .map(str::to_string);
        let etag = item.get("etag").and_then(Value::as_str).map(str::to_string);
        let updated_at = item
            .get("updated")
            .and_then(Value::as_str)
            .map(str::to_string);

        let start_obj = item.get("start");
        let end_obj = item.get("end");
        let (start_at, end_at, all_day, timezone) = if let (Some(sd), Some(ed)) = (
            start_obj
                .and_then(|o| o.get("dateTime"))
                .and_then(Value::as_str),
            end_obj
                .and_then(|o| o.get("dateTime"))
                .and_then(Value::as_str),
        ) {
            let tz = start_obj
                .and_then(|o| o.get("timeZone"))
                .and_then(Value::as_str)
                .unwrap_or("UTC")
                .to_string();
            (sd.to_string(), ed.to_string(), false, tz)
        } else if let (Some(sd), Some(ed)) = (
            start_obj
                .and_then(|o| o.get("date"))
                .and_then(Value::as_str),
            end_obj.and_then(|o| o.get("date")).and_then(Value::as_str),
        ) {
            (
                format!("{sd}T00:00:00Z"),
                format!("{ed}T00:00:00Z"),
                true,
                "UTC".to_string(),
            )
        } else {
            continue;
        };

        events.push(GoogleEventItem {
            id: id.to_string(),
            status,
            summary,
            description,
            location,
            start_at,
            end_at,
            all_day,
            timezone,
            etag,
            updated_at,
        });
    }

    Ok(GoogleEventsPage {
        events,
        next_sync_token,
        full_resync_required: false,
    })
}

pub async fn upsert_google_event(
    client: &reqwest::Client,
    access_token: &str,
    google_calendar_id: &str,
    external_event_id: Option<&str>,
    title: &str,
    description: Option<&str>,
    location: Option<&str>,
    start_at: &str,
    end_at: &str,
    all_day: bool,
    timezone: &str,
) -> Result<(String, Option<String>, Option<String>), String> {
    let encoded_cal = url_encode_component(google_calendar_id);
    let payload = if all_day {
        serde_json::json!({
            "summary": title,
            "description": description,
            "location": location,
            "start": { "date": &start_at[..10.min(start_at.len())] },
            "end": { "date": &end_at[..10.min(end_at.len())] },
        })
    } else {
        serde_json::json!({
            "summary": title,
            "description": description,
            "location": location,
            "start": { "dateTime": start_at, "timeZone": timezone },
            "end": { "dateTime": end_at, "timeZone": timezone },
        })
    };

    let resp = if let Some(ev_id) = external_event_id {
        let url = format!(
            "{GOOGLE_CALENDAR_API_BASE}/calendars/{encoded_cal}/events/{}",
            url_encode_component(ev_id)
        );
        client
            .patch(&url)
            .bearer_auth(access_token)
            .json(&payload)
            .send()
            .await
    } else {
        let url = format!("{GOOGLE_CALENDAR_API_BASE}/calendars/{encoded_cal}/events");
        client
            .post(&url)
            .bearer_auth(access_token)
            .json(&payload)
            .send()
            .await
    }
    .map_err(|_| "Network error writing event to Google Calendar.".to_string())?;

    if !resp.status().is_success() {
        return Err(format!(
            "Google Calendar API rejected event write (HTTP {}).",
            resp.status().as_u16()
        ));
    }

    let body: Value = resp
        .json()
        .await
        .map_err(|_| "Invalid Google Calendar write response.".to_string())?;
    let id = body
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| "Google Calendar write response missing event id.".to_string())?
        .to_string();
    let etag = body.get("etag").and_then(Value::as_str).map(str::to_string);
    let updated = body
        .get("updated")
        .and_then(Value::as_str)
        .map(str::to_string);
    Ok((id, etag, updated))
}

#[cfg(test)]
mod loopback_tests {
    use super::*;
    use crate::security::InMemoryCredentialStore;

    #[test]
    fn parses_oauth_callback_and_validates_csrf_state() {
        let req = "GET /oauth/google/callback?state=abc123&code=4%2F0AfJohX_test HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n";
        let ok = parse_oauth_callback_request(req, "abc123").expect("valid callback");
        assert_eq!(ok.code, "4/0AfJohX_test");
        assert_eq!(ok.state, "abc123");

        let mismatch = parse_oauth_callback_request(req, "different_state");
        assert!(mismatch.is_err());
        assert!(mismatch.unwrap_err().contains("state mismatch"));

        let denied = "GET /oauth/google/callback?error=access_denied&error_description=User+cancelled HTTP/1.1\r\n\r\n";
        let denied_err = parse_oauth_callback_request(denied, "abc123").unwrap_err();
        assert!(denied_err.contains("access_denied"));
    }

    #[test]
    fn extracts_custom_loopback_port_only_when_explicitly_customized() {
        let default_cfg = GoogleOAuthClientConfig {
            client_id: "id".into(),
            client_secret: None,
            redirect_uri: DEFAULT_GOOGLE_REDIRECT_URI.into(),
        };
        assert!(extract_custom_loopback_port(Some(&default_cfg)).is_none());

        let custom_cfg = GoogleOAuthClientConfig {
            client_id: "id".into(),
            client_secret: None,
            redirect_uri: "http://127.0.0.1:51999/custom/callback".into(),
        };
        assert_eq!(
            extract_custom_loopback_port(Some(&custom_cfg)),
            Some((51999, "/custom/callback".to_string()))
        );
    }

    #[test]
    fn custom_vault_client_overrides_and_clears_cleanly() {
        let store = InMemoryCredentialStore::default();
        let saved = save_client_config(
            &store,
            "my-client.apps.googleusercontent.com",
            Some("my-secret"),
            None,
        )
        .expect("save custom");
        assert!(saved.configured);
        assert_eq!(saved.source, "custom");
        assert!(saved.has_client_secret);

        let cleared = clear_custom_client_config(&store).expect("clear custom");
        assert_ne!(cleared.source, "custom");
    }
}
