pub mod tokenmurah;
pub mod openai;
pub mod gemini;

#[derive(Clone)]
pub struct ProviderConfig {
    pub base_url: String,
    pub api_key: String,
}