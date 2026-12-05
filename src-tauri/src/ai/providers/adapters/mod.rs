pub mod gemini;
pub mod openai;
pub mod tokenmurah;

#[derive(Clone)]
pub struct ProviderConfig {
    pub base_url: String,
    pub api_key: String,
}
