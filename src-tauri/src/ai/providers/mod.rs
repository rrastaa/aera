use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::task::{Poll, Waker};

pub mod adapters;
pub mod mock;

use crate::ai::error::AIError;
use serde::{Deserialize, Serialize};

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

// Token pembatalan async berbasis Waker tanpa busy-wait atau dependency tambahan
#[derive(Clone, Default)]
pub struct StreamCancelToken {
    cancelled: Arc<AtomicBool>,
    waker: Arc<Mutex<Option<Waker>>>,
}

impl StreamCancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    // Menandai pembatalan dan membangunkan future yang sedang menunggu
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.waker.lock() {
            if let Some(waker) = guard.take() {
                waker.wake();
            }
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    // Future yang selesai seketika saat token dibatalkan
    pub async fn wait_cancelled(&self) {
        std::future::poll_fn(|cx| {
            if self.is_cancelled() {
                return Poll::Ready(());
            }

            if let Ok(mut guard) = self.waker.lock() {
                *guard = Some(cx.waker().clone());
            }

            // Cek ulang setelah menyimpan waker untuk menghindari race condition
            if self.is_cancelled() {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await
    }
}

// Menjalankan future hingga selesai atau langsung menghentikannya saat dibatalkan
pub async fn await_or_cancel<T, F: Future<Output = T>>(
    fut: F,
    cancel_token: &StreamCancelToken,
) -> Option<T> {
    let mut fut = std::pin::pin!(fut);
    let mut cancel_fut = std::pin::pin!(cancel_token.wait_cancelled());

    std::future::poll_fn(|cx| {
        if cancel_fut.as_mut().poll(cx).is_ready() {
            return Poll::Ready(None);
        }

        match fut.as_mut().poll(cx) {
            Poll::Ready(value) => Poll::Ready(Some(value)),
            Poll::Pending => Poll::Pending,
        }
    })
    .await
}

// Abstraksi provider streaming agar gateway dapat diuji dengan mock tanpa dependensi jaringan
pub trait StreamProvider: Send + Sync {
    fn name(&self) -> &str;

    fn stream_generate<'a>(
        &'a self,
        request: AIRequest,
        cancel_token: &'a StreamCancelToken,
        on_chunk: &'a mut (dyn FnMut(&str) -> bool + Send),
    ) -> Pin<Box<dyn Future<Output = Result<AIResponse, AIError>> + Send + 'a>>;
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
