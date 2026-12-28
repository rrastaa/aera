use std::time::Duration;

pub mod gemini;
pub mod openai;
pub mod tokenmurah;

pub const DEFAULT_CONNECT_TIMEOUT_SECS: u64 = 15;
pub const DEFAULT_REQUEST_TIMEOUT_SECS: u64 = 90;

#[derive(Clone)]
pub struct ProviderConfig {
    pub base_url: String,
    pub api_key: String,
    pub timeout: Duration,
}

impl ProviderConfig {
    pub fn new(base_url: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            api_key: api_key.into(),
            timeout: Duration::from_secs(DEFAULT_REQUEST_TIMEOUT_SECS),
        }
    }

    pub fn shared(base_url: impl Into<String>) -> Self {
        Self::new(base_url, String::new())
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

/// Membuat HTTP client bersama dengan timeout koneksi yang aman untuk seluruh provider.
pub fn build_shared_http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent("Aera/0.1.0")
        .connect_timeout(Duration::from_secs(DEFAULT_CONNECT_TIMEOUT_SECS))
        .pool_max_idle_per_host(6)
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}
