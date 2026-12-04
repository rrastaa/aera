use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub mod adapters;
pub mod mock;

use serde::{Deserialize, Serialize};
use crate::ai::error::AIError;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AIResponseMode {
    Quick,
    Conversation,
    Deep,
}

#[derive(Debug, Clone)]
pub struct AIMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone)]
pub struct AIRequest {
    pub messages: Vec<AIMessage>,
    pub model: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AIResponse {
    pub content: String,
    pub model: String,
    pub provider: String,
}

pub trait AIProvider: Send + Sync {
    fn name(&self) -> &str;

    fn generate(
        &self,
        request: AIRequest,
    ) -> Pin<Box<dyn Future<Output = Result<AIResponse, AIError>> + Send + '_>>;
}

pub struct ProviderRegistry {
    providers: HashMap<String, Arc<dyn AIProvider>>,
}

impl ProviderRegistry {
    pub fn new() -> Self {
        Self {
            providers: HashMap::new(),
        }
    }

    pub fn register(&mut self, id: String, provider: Arc<dyn AIProvider>) {
        self.providers.insert(id, provider);
    }

    pub fn get(&self, id: &str) -> Result<Arc<dyn AIProvider>, String> {
        self.providers
            .get(id)
            .cloned()
            .ok_or_else(|| format!("Provider '{}' tidak ditemukan", id))
    }
}

#[cfg(test)]
mod registry_tests {
    use super::*;
    use crate::ai::providers::mock::MockProvider;

    #[test]
    fn creates_empty_registry() {
        let registry = ProviderRegistry::new();

        assert!(registry.providers.is_empty());
    }

    #[test]
    fn registers_and_retrieves_provider() {
        let mut registry = ProviderRegistry::new();

        registry.register("primary".to_string(), Arc::new(MockProvider::success()));

        let result = registry.get("primary");

        assert!(result.is_ok());
        assert_eq!(result.unwrap().name(), "Mock Provider");
    }

    #[test]
    fn returns_error_for_unknown_provider() {
        let registry = ProviderRegistry::new();

        let result = registry.get("unknown");

        assert!(result.is_err());

        match result {
            Err(error) => {
                assert_eq!(error, "Provider 'unknown' tidak ditemukan");
            }
            Ok(_) => panic!("Expected an error, but got a provider"),
        }
    }
}
