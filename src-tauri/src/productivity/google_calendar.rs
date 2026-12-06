use chrono::{Duration, Utc};
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::security::CredentialStore;

pub const GOOGLE_OAUTH_CLIENT_SECRET_REF: &str = "oauth_client:google_calendar";
pub const GOOGLE_AUTH_ENDPOINT: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const GOOGLE_TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";
pub const GOOGLE_CALENDAR_API_BASE: &str = "https://www.googleapis.com/calendar/v3";
pub const GOOGLE_CALENDAR_SCOPE: &str =
    "https://www.googleapis.com/auth/calendar https://www.googleapis.com/auth/userinfo.email";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleOAuthClientConfig {
    pub client_id: String,
    pub client_secret: Option<String>,
    pub redirect_uri: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleOAuthClientStatus {
    pub configured: bool,
    pub redirect_uri: String,
    pub has_client_secret: bool,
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
        .unwrap_or("http://127.0.0.1:43821/oauth/google/callback")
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
    Ok(GoogleOAuthClientStatus {
        configured: true,
        redirect_uri: redirect,
        has_client_secret: cfg.client_secret.is_some(),
    })
}

pub fn get_client_config(
    store: &dyn CredentialStore,
) -> Result<Option<GoogleOAuthClientConfig>, String> {
    let Some(raw) = store.get_secret(GOOGLE_OAUTH_CLIENT_SECRET_REF)? else {
        return Ok(None);
    };
    serde_json::from_str::<GoogleOAuthClientConfig>(&raw)
        .map(Some)
        .map_err(|_| "Corrupted Google OAuth client configuration in vault.".to_string())
}

pub fn get_client_status(store: &dyn CredentialStore) -> Result<GoogleOAuthClientStatus, String> {
    match get_client_config(store)? {
        Some(cfg) => Ok(GoogleOAuthClientStatus {
            configured: true,
            redirect_uri: cfg.redirect_uri,
            has_client_secret: cfg.client_secret.is_some(),
        }),
        None => Ok(GoogleOAuthClientStatus {
            configured: false,
            redirect_uri: "http://127.0.0.1:43821/oauth/google/callback".to_string(),
            has_client_secret: false,
        }),
    }
}

pub fn build_pkce_auth_session(store: &dyn CredentialStore) -> Result<GoogleAuthSession, String> {
    let cfg = get_client_config(store)?.ok_or_else(|| {
        "Google OAuth Client ID is not configured yet. Configure your Google Cloud Desktop OAuth credentials in Calendar Sync settings first."
            .to_string()
    })?;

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
        url_encode_component(&cfg.redirect_uri),
        url_encode_component(GOOGLE_CALENDAR_SCOPE),
        url_encode_component(&code_challenge),
        url_encode_component(&state),
    );

    Ok(GoogleAuthSession {
        auth_url,
        state,
        code_verifier,
        redirect_uri: cfg.redirect_uri,
    })
}

pub async fn exchange_auth_code(
    client: &reqwest::Client,
    store: &dyn CredentialStore,
    connection_id: &str,
    code: &str,
    code_verifier: &str,
) -> Result<GoogleTokenBundle, String> {
    let cfg = get_client_config(store)?
        .ok_or_else(|| "Google OAuth client configuration missing.".to_string())?;

    let mut form: Vec<(&str, String)> = vec![
        ("grant_type", "authorization_code".to_string()),
        ("code", code.trim().to_string()),
        ("client_id", cfg.client_id.clone()),
        ("redirect_uri", cfg.redirect_uri.clone()),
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
        return Err(format!(
            "Google OAuth token exchange failed (HTTP {}).",
            resp.status().as_u16()
        ));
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

    let bundle = GoogleTokenBundle {
        access_token,
        refresh_token,
        expires_at: (Utc::now() + Duration::seconds(expires_in.saturating_sub(60))).to_rfc3339(),
        scope,
    };

    let encoded = serde_json::to_string(&bundle).map_err(|e| e.to_string())?;
    store.save_secret(&token_secret_ref(connection_id), &encoded)?;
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
