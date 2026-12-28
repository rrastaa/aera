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

pub const PROVIDER_TOKENMURAH: &str = "tokenmurah";
pub const PROVIDER_OPENAI: &str = "openai";
pub const PROVIDER_GEMINI: &str = "gemini";
pub const PROVIDER_CUSTOM: &str = "custom";

pub const SUPPORTED_PROVIDERS: [&str; 4] = [
    PROVIDER_TOKENMURAH,
    PROVIDER_OPENAI,
    PROVIDER_GEMINI,
    PROVIDER_CUSTOM,
];

pub fn is_supported_provider(id: &str) -> bool {
    SUPPORTED_PROVIDERS.contains(&id)
}

pub fn provider_display_name(id: &str) -> &'static str {
    match id {
        PROVIDER_TOKENMURAH => "TokenMurah",
        PROVIDER_OPENAI => "OpenAI Direct",
        PROVIDER_GEMINI => "Google Gemini",
        PROVIDER_CUSTOM => "Custom (OpenAI-Compatible)",
        _ => "Unknown Provider",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIFileAttachment {
    pub file_id: String,
    pub filename: String,
    pub mime_type: String,
    pub category: String,
    /// Base64-encoded binary content for provider-native vision or PDF transport.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inline_base64: Option<String>,
    /// Adapted textual/structured representation (for Office docs, CSV, code, or fallback transport).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapted_text: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AIRequest {
    pub messages: Vec<AIMessage>,
    pub model: String,
    pub attachments: Vec<AIFileAttachment>,
    /// When true (Quick mode), instructs supporting models (e.g. Gemini 2.5 Flash) to minimize hidden thinking tokens for sub-second TTFB.
    pub fast_mode: bool,
}

impl AIRequest {
    pub fn new(messages: Vec<AIMessage>, model: impl Into<String>) -> Self {
        Self {
            messages,
            model: model.into(),
            attachments: Vec::new(),
            fast_mode: false,
        }
    }

    pub fn with_attachments(mut self, attachments: Vec<AIFileAttachment>) -> Self {
        self.attachments = attachments;
        self
    }

    pub fn with_fast_mode(mut self, fast_mode: bool) -> Self {
        self.fast_mode = fast_mode;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutingDecisionMetadata {
    pub user_mode: AIResponseMode,
    pub actual_provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_variant_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_variant_name: Option<String>,
    pub actual_model: String,
    pub actual_model_display_name: String,
    pub is_attachment_route: bool,
    pub auto_selected: bool,
    #[serde(default)]
    pub required_capabilities: Vec<String>,
    pub routing_label: String,
    pub routing_reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FallbackMetadata {
    pub primary_provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_variant_id: Option<String>,
    pub primary_model: String,
    pub fallback_provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_variant_id: Option<String>,
    pub fallback_model: Option<String>,
    pub fallback_used: bool,
    pub fallback_reason: Option<String>,
    pub final_outcome: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AIResponse {
    pub content: String,
    pub model: String,
    pub provider: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback: Option<FallbackMetadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub routing: Option<RoutingDecisionMetadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generated_files: Option<Vec<crate::database::repositories::files::FileRecord>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_updates: Option<Vec<crate::ai::memory::MemoryUpdateSummary>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes_updated: Option<bool>,
}

impl AIResponse {
    pub fn new(
        content: impl Into<String>,
        model: impl Into<String>,
        provider: impl Into<String>,
    ) -> Self {
        Self {
            content: content.into(),
            model: model.into(),
            provider: provider.into(),
            variant_id: None,
            variant_name: None,
            fallback: None,
            routing: None,
            generated_files: None,
            memory_updates: None,
            notes_updated: None,
        }
    }

    pub fn with_variant(
        mut self,
        variant_id: impl Into<String>,
        variant_name: impl Into<String>,
    ) -> Self {
        self.variant_id = Some(variant_id.into());
        self.variant_name = Some(variant_name.into());
        self
    }

    pub fn with_routing(mut self, routing: RoutingDecisionMetadata) -> Self {
        self.routing = Some(routing);
        self
    }

    pub fn with_generated_files(
        mut self,
        files: Vec<crate::database::repositories::files::FileRecord>,
    ) -> Self {
        if !files.is_empty() {
            self.generated_files = Some(files);
        }
        self
    }

    pub fn with_memory_updates(
        mut self,
        updates: Vec<crate::ai::memory::MemoryUpdateSummary>,
    ) -> Self {
        if !updates.is_empty() {
            self.memory_updates = Some(updates);
        }
        self
    }

    pub fn with_notes_updated(mut self, updated: bool) -> Self {
        if updated {
            self.notes_updated = Some(true);
        }
        self
    }
}

pub trait AIProvider: Send + Sync {
    fn name(&self) -> &str;

    fn generate(
        &self,
        request: AIRequest,
    ) -> Pin<Box<dyn Future<Output = Result<AIResponse, AIError>> + Send + '_>>;

    fn variant_id(&self) -> Option<&str> {
        None
    }

    fn variant_name(&self) -> Option<&str> {
        None
    }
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

    fn variant_id(&self) -> Option<&str> {
        None
    }

    fn variant_name(&self) -> Option<&str> {
        None
    }
}

/// Kontrak adapter induk tunggal agar dapat dipakai bersamaan oleh banyak varian secara stateless
/// dengan kredensial spesifik per permintaan tanpa pernah menggandakan adapter atau berbagi key mutable.
pub trait VariantCapableProvider: AIProvider + StreamProvider {
    fn generate_with_api_key<'a>(
        &'a self,
        request: AIRequest,
        api_key: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<AIResponse, AIError>> + Send + 'a>>;

    fn stream_generate_with_api_key<'a>(
        &'a self,
        request: AIRequest,
        api_key: &'a str,
        cancel_token: &'a StreamCancelToken,
        on_chunk: &'a mut (dyn FnMut(&str) -> bool + Send),
    ) -> Pin<Box<dyn Future<Output = Result<AIResponse, AIError>> + Send + 'a>>;

    fn list_models_with_api_key<'a>(
        &'a self,
        api_key: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<String>, String>> + Send + 'a>>;

    fn generate_with_api_key_and_base_url<'a>(
        &'a self,
        request: AIRequest,
        api_key: &'a str,
        _base_url: Option<&'a str>,
    ) -> Pin<Box<dyn Future<Output = Result<AIResponse, AIError>> + Send + 'a>> {
        self.generate_with_api_key(request, api_key)
    }

    fn stream_generate_with_api_key_and_base_url<'a>(
        &'a self,
        request: AIRequest,
        api_key: &'a str,
        _base_url: Option<&'a str>,
        cancel_token: &'a StreamCancelToken,
        on_chunk: &'a mut (dyn FnMut(&str) -> bool + Send),
    ) -> Pin<Box<dyn Future<Output = Result<AIResponse, AIError>> + Send + 'a>> {
        self.stream_generate_with_api_key(request, api_key, cancel_token, on_chunk)
    }

    fn list_models_with_api_key_and_base_url<'a>(
        &'a self,
        api_key: &'a str,
        _base_url: Option<&'a str>,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<String>, String>> + Send + 'a>> {
        self.list_models_with_api_key(api_key)
    }
}

/// Pengikat ringan berumur-request antara adapter induk bersama dan satu kredensial varian terisolasi.
/// Menjaga `api_key` tetap imutabel per request sehingga eksekusi konkuren antar-varian selalu aman.
pub struct VariantBoundProvider {
    adapter: Arc<dyn VariantCapableProvider>,
    provider_id: String,
    variant_id: String,
    variant_name: String,
    api_key: String,
    base_url: Option<String>,
}

impl std::fmt::Debug for VariantBoundProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VariantBoundProvider")
            .field("provider_id", &self.provider_id)
            .field("variant_id", &self.variant_id)
            .field("variant_name", &self.variant_name)
            .field("api_key", &"[REDACTED]")
            .finish()
    }
}

impl VariantBoundProvider {
    pub fn new(
        adapter: Arc<dyn VariantCapableProvider>,
        provider_id: impl Into<String>,
        variant_id: impl Into<String>,
        variant_name: impl Into<String>,
        api_key: impl Into<String>,
    ) -> Self {
        Self::with_base_url(adapter, provider_id, variant_id, variant_name, api_key, None)
    }

    pub fn with_base_url(
        adapter: Arc<dyn VariantCapableProvider>,
        provider_id: impl Into<String>,
        variant_id: impl Into<String>,
        variant_name: impl Into<String>,
        api_key: impl Into<String>,
        base_url: Option<String>,
    ) -> Self {
        Self {
            adapter,
            provider_id: provider_id.into(),
            variant_id: variant_id.into(),
            variant_name: variant_name.into(),
            api_key: api_key.into(),
            base_url,
        }
    }
}

impl AIProvider for VariantBoundProvider {
    fn name(&self) -> &str {
        provider_display_name(&self.provider_id)
    }

    fn variant_id(&self) -> Option<&str> {
        Some(&self.variant_id)
    }

    fn variant_name(&self) -> Option<&str> {
        Some(&self.variant_name)
    }

    fn generate(
        &self,
        request: AIRequest,
    ) -> Pin<Box<dyn Future<Output = Result<AIResponse, AIError>> + Send + '_>> {
        Box::pin(async move {
            let mut resp = self
                .adapter
                .generate_with_api_key_and_base_url(request, &self.api_key, self.base_url.as_deref())
                .await?;
            resp = resp.with_variant(self.variant_id.clone(), self.variant_name.clone());
            Ok(resp)
        })
    }
}

impl StreamProvider for VariantBoundProvider {
    fn name(&self) -> &str {
        provider_display_name(&self.provider_id)
    }

    fn variant_id(&self) -> Option<&str> {
        Some(&self.variant_id)
    }

    fn variant_name(&self) -> Option<&str> {
        Some(&self.variant_name)
    }

    fn stream_generate<'a>(
        &'a self,
        request: AIRequest,
        cancel_token: &'a StreamCancelToken,
        on_chunk: &'a mut (dyn FnMut(&str) -> bool + Send),
    ) -> Pin<Box<dyn Future<Output = Result<AIResponse, AIError>> + Send + 'a>> {
        Box::pin(async move {
            let mut resp = self
                .adapter
                .stream_generate_with_api_key_and_base_url(
                    request,
                    &self.api_key,
                    self.base_url.as_deref(),
                    cancel_token,
                    on_chunk,
                )
                .await?;
            resp = resp.with_variant(self.variant_id.clone(), self.variant_name.clone());
            Ok(resp)
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    pub text_generation: bool,
    pub streaming: bool,
    pub cancellation: bool,
    pub system_instruction: bool,
    pub dynamic_model_listing: bool,
    #[serde(default)]
    pub vision: bool,
    #[serde(default)]
    pub image_input: bool,
    #[serde(default)]
    pub document_input: bool,
    #[serde(default)]
    pub pdf_input: bool,
    #[serde(default)]
    pub structured_output: bool,
    #[serde(default)]
    pub tool_calling: bool,
    #[serde(default)]
    pub long_context: bool,
    #[serde(default)]
    pub image_generation: bool,
}

impl ProviderCapabilities {
    pub const fn full() -> Self {
        Self {
            text_generation: true,
            streaming: true,
            cancellation: true,
            system_instruction: true,
            dynamic_model_listing: true,
            vision: true,
            image_input: true,
            document_input: true,
            pdf_input: true,
            structured_output: true,
            tool_calling: true,
            long_context: true,
            image_generation: false,
        }
    }

    #[allow(dead_code)]
    pub const fn text_only() -> Self {
        Self {
            text_generation: true,
            streaming: true,
            cancellation: true,
            system_instruction: true,
            dynamic_model_listing: true,
            vision: false,
            image_input: false,
            document_input: true,
            pdf_input: false,
            structured_output: true,
            tool_calling: true,
            long_context: false,
            image_generation: false,
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub const fn basic_generation() -> Self {
        Self {
            text_generation: true,
            streaming: false,
            cancellation: false,
            system_instruction: true,
            dynamic_model_listing: false,
            vision: false,
            image_input: false,
            document_input: true,
            pdf_input: false,
            structured_output: false,
            tool_calling: false,
            long_context: false,
            image_generation: false,
        }
    }

    pub fn supports(&self, capability: ProviderCapability) -> bool {
        match capability {
            ProviderCapability::TextGeneration => self.text_generation,
            ProviderCapability::Streaming => self.streaming,
            ProviderCapability::Cancellation => self.cancellation,
            ProviderCapability::SystemInstruction => self.system_instruction,
            ProviderCapability::DynamicModelListing => self.dynamic_model_listing,
            ProviderCapability::Vision => self.vision,
            ProviderCapability::ImageInput => self.image_input,
            ProviderCapability::DocumentInput => self.document_input,
            ProviderCapability::PDFInput => self.pdf_input,
            ProviderCapability::StructuredOutput => self.structured_output,
            ProviderCapability::ToolCalling => self.tool_calling,
            ProviderCapability::LongContext => self.long_context,
            ProviderCapability::ImageGeneration => self.image_generation,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderCapability {
    TextGeneration,
    Streaming,
    Cancellation,
    SystemInstruction,
    DynamicModelListing,
    Vision,
    ImageInput,
    DocumentInput,
    PDFInput,
    StructuredOutput,
    ToolCalling,
    LongContext,
    ImageGeneration,
}

impl ProviderCapability {
    pub const fn label(&self) -> &'static str {
        match self {
            Self::TextGeneration => "Text",
            Self::Streaming => "Streaming",
            Self::Cancellation => "Cancellation",
            Self::SystemInstruction => "System",
            Self::DynamicModelListing => "Model Listing",
            Self::Vision => "Vision",
            Self::ImageInput => "Image Input",
            Self::DocumentInput => "Document Input",
            Self::PDFInput => "Native PDF",
            Self::StructuredOutput => "Structured Output",
            Self::ToolCalling => "Tool Calling",
            Self::LongContext => "Long Context",
            Self::ImageGeneration => "Image Generation",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderAvailability {
    Available,
    MissingCredentials,
    NotRegistered,
    UnsupportedProvider,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderMetadata {
    pub id: String,
    pub display_name: String,
    pub capabilities: ProviderCapabilities,
    pub configured: bool,
    pub available: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisteredVariant {
    pub id: String,
    pub provider_id: String,
    pub name: String,
    #[serde(default)]
    pub base_url: Option<String>,
    pub enabled: bool,
    pub configured: bool,
}

struct RegisteredEntry {
    metadata: ProviderMetadata,
    provider: Option<Arc<dyn AIProvider>>,
    stream_provider: Option<Arc<dyn StreamProvider>>,
    variant_adapter: Option<Arc<dyn VariantCapableProvider>>,
}

/// Registry terpusat untuk seluruh AI provider dan varian yang didukung AERA.
/// Adapter protokol disimpan tepat satu kali per provider induk dan dibagi secara stateless oleh varian.
pub struct ProviderRegistry {
    entries: HashMap<String, RegisteredEntry>,
    variants: HashMap<String, RegisteredVariant>,
}

impl Default for ProviderRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ProviderRegistry {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            variants: HashMap::new(),
        }
    }

    /// Mendaftarkan provider non-streaming standar (misalnya untuk unit test / mock).
    /// Menolak ID kosong atau duplikasi pendaftaran.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn register(
        &mut self,
        id: impl Into<String>,
        provider: Arc<dyn AIProvider>,
    ) -> Result<(), String> {
        let id = id.into();
        let trimmed = id.trim();
        if trimmed.is_empty() {
            return Err("Provider ID tidak boleh kosong".to_string());
        }
        if self.entries.contains_key(trimmed) {
            return Err(format!("Provider '{}' sudah terdaftar", trimmed));
        }

        let display_name = provider.name().to_string();
        self.entries.insert(
            trimmed.to_string(),
            RegisteredEntry {
                metadata: ProviderMetadata {
                    id: trimmed.to_string(),
                    display_name,
                    capabilities: ProviderCapabilities::basic_generation(),
                    configured: true,
                    available: true,
                },
                provider: Some(provider),
                stream_provider: None,
                variant_adapter: None,
            },
        );
        Ok(())
    }

    /// Mendaftarkan adapter induk tunggal yang dapat dipakai bersamaan oleh banyak varian.
    pub fn register_shared_adapter<P>(
        &mut self,
        id: &str,
        display_name: &str,
        capabilities: ProviderCapabilities,
        adapter: Arc<P>,
    ) -> Result<(), String>
    where
        P: VariantCapableProvider + 'static,
    {
        let trimmed = id.trim();
        if trimmed.is_empty() {
            return Err("Provider ID tidak boleh kosong".to_string());
        }
        if !is_supported_provider(trimmed) {
            return Err(format!("Provider '{}' tidak didukung", trimmed));
        }
        if self.entries.contains_key(trimmed) {
            return Err(format!("Provider '{}' sudah terdaftar", trimmed));
        }

        let ai_arc: Arc<dyn AIProvider> = adapter.clone();
        let stream_arc: Arc<dyn StreamProvider> = adapter.clone();
        let variant_arc: Arc<dyn VariantCapableProvider> = adapter;

        self.entries.insert(
            trimmed.to_string(),
            RegisteredEntry {
                metadata: ProviderMetadata {
                    id: trimmed.to_string(),
                    display_name: display_name.to_string(),
                    capabilities,
                    configured: false,
                    available: false,
                },
                provider: Some(ai_arc),
                stream_provider: Some(stream_arc),
                variant_adapter: Some(variant_arc),
            },
        );
        Ok(())
    }

    /// Mendaftarkan varian di bawah parent provider yang sudah terdaftar tanpa menggandakan adapter.
    pub fn register_variant(&mut self, variant: RegisteredVariant) -> Result<(), String> {
        let vid = variant.id.trim().to_string();
        let pid = variant.provider_id.trim().to_string();
        if vid.is_empty() {
            return Err("Variant ID cannot be empty.".to_string());
        }
        if variant.name.trim().is_empty() {
            return Err("Variant name cannot be empty.".to_string());
        }
        if !is_supported_provider(&pid) {
            return Err(format!("Provider '{}' tidak didukung", pid));
        }
        if self.variants.contains_key(&vid) {
            return Err(format!("Provider variant '{}' sudah terdaftar", vid));
        }
        let parent = self.entries.get_mut(&pid).ok_or_else(|| {
            format!(
                "Parent provider '{}' belum terdaftar di ProviderRegistry",
                pid
            )
        })?;

        if variant.enabled && variant.configured {
            parent.metadata.configured = true;
            parent.metadata.available = true;
        }

        self.variants.insert(
            vid.clone(),
            RegisteredVariant {
                id: vid,
                provider_id: pid,
                name: variant.name,
                base_url: variant.base_url,
                enabled: variant.enabled,
                configured: variant.configured,
            },
        );
        Ok(())
    }

    #[allow(dead_code)]
    pub fn get_variant_meta(&self, variant_id: &str) -> Option<&RegisteredVariant> {
        self.variants.get(variant_id.trim())
    }

    pub fn is_variant_available(&self, variant_id: &str) -> bool {
        self.variants.get(variant_id.trim()).is_some_and(|v| {
            v.enabled
                && v.configured
                && self
                    .entries
                    .get(&v.provider_id)
                    .is_some_and(|e| e.variant_adapter.is_some())
        })
    }

    pub fn get_variant_adapter(
        &self,
        variant_id: &str,
    ) -> Result<(RegisteredVariant, Arc<dyn VariantCapableProvider>), String> {
        let variant = self
            .variants
            .get(variant_id.trim())
            .cloned()
            .ok_or_else(|| format!("Provider variant '{}' was not found.", variant_id))?;

        let parent = self.entries.get(&variant.provider_id).ok_or_else(|| {
            format!(
                "Parent provider '{}' is not registered.",
                provider_display_name(&variant.provider_id)
            )
        })?;

        let adapter = parent.variant_adapter.clone().ok_or_else(|| {
            format!(
                "Shared protocol adapter for provider '{}' is unavailable.",
                provider_display_name(&variant.provider_id)
            )
        })?;

        Ok((variant, adapter))
    }

    /// Memecahkan jalur `Provider → Provider Variant → Credential → Shared Adapter` secara aman dan stateless.
    pub fn resolve_variant_provider(
        &self,
        variant_id: &str,
        credentials: &dyn crate::security::CredentialStore,
    ) -> Result<VariantBoundProvider, String> {
        let (variant, adapter) = self.get_variant_adapter(variant_id)?;

        if !variant.enabled {
            return Err(format!(
                "Provider variant '{}' ({}) is disabled. Enable it in Settings first.",
                variant.name,
                provider_display_name(&variant.provider_id)
            ));
        }

        let api_key = credentials.get_variant(&variant.id)?.ok_or_else(|| {
            format!(
                "Provider variant '{}' ({}) does not have an API key configured.",
                variant.name,
                provider_display_name(&variant.provider_id)
            )
        })?;

        Ok(VariantBoundProvider::with_base_url(
            adapter,
            variant.provider_id,
            variant.id,
            variant.name,
            api_key,
            variant.base_url,
        ))
    }

    /// Mendaftarkan provider penuh yang mendukung AIProvider + StreamProvider + kapabilitas eksplisit.
    pub fn register_streaming<P>(
        &mut self,
        id: &str,
        display_name: &str,
        capabilities: ProviderCapabilities,
        provider: Arc<P>,
    ) -> Result<(), String>
    where
        P: AIProvider + StreamProvider + 'static,
    {
        let trimmed = id.trim();
        if trimmed.is_empty() {
            return Err("Provider ID tidak boleh kosong".to_string());
        }
        if !is_supported_provider(trimmed) {
            return Err(format!("Provider '{}' tidak didukung", trimmed));
        }
        if self.entries.contains_key(trimmed) {
            return Err(format!("Provider '{}' sudah terdaftar", trimmed));
        }

        let ai_arc: Arc<dyn AIProvider> = provider.clone();
        let stream_arc: Arc<dyn StreamProvider> = provider;

        self.entries.insert(
            trimmed.to_string(),
            RegisteredEntry {
                metadata: ProviderMetadata {
                    id: trimmed.to_string(),
                    display_name: display_name.to_string(),
                    capabilities,
                    configured: true,
                    available: true,
                },
                provider: Some(ai_arc),
                stream_provider: Some(stream_arc),
                variant_adapter: None,
            },
        );
        Ok(())
    }

    /// Mendaftarkan metadata provider yang didukung namun belum memiliki kredensial API key.
    #[allow(dead_code)]
    pub fn register_unconfigured(
        &mut self,
        id: &str,
        display_name: &str,
        capabilities: ProviderCapabilities,
    ) -> Result<(), String> {
        let trimmed = id.trim();
        if !is_supported_provider(trimmed) {
            return Err(format!("Provider '{}' tidak didukung", trimmed));
        }
        if self.entries.contains_key(trimmed) {
            return Err(format!("Provider '{}' sudah terdaftar", trimmed));
        }

        self.entries.insert(
            trimmed.to_string(),
            RegisteredEntry {
                metadata: ProviderMetadata {
                    id: trimmed.to_string(),
                    display_name: display_name.to_string(),
                    capabilities,
                    configured: false,
                    available: false,
                },
                provider: None,
                stream_provider: None,
                variant_adapter: None,
            },
        );
        Ok(())
    }

    pub fn get(&self, id: &str) -> Result<Arc<dyn AIProvider>, String> {
        match self.entries.get(id) {
            Some(entry) => entry.provider.clone().ok_or_else(|| {
                format!(
                    "Provider '{}' belum dikonfigurasi. Tambahkan API key di Settings.",
                    entry.metadata.display_name
                )
            }),
            None => {
                if !is_supported_provider(id) {
                    Err(format!("Provider '{}' tidak ditemukan", id))
                } else {
                    Err(format!("Provider '{}' belum terdaftar di sesi aktif", id))
                }
            }
        }
    }

    pub fn get_stream(&self, id: &str) -> Result<Arc<dyn StreamProvider>, String> {
        match self.entries.get(id) {
            Some(entry) => {
                if !entry.metadata.configured {
                    return Err(format!(
                        "Provider '{}' belum dikonfigurasi. Tambahkan API key di Settings.",
                        entry.metadata.display_name
                    ));
                }
                if !entry.metadata.capabilities.streaming {
                    return Err(format!(
                        "Provider '{}' tidak mendukung streaming",
                        entry.metadata.display_name
                    ));
                }
                entry.stream_provider.clone().ok_or_else(|| {
                    format!(
                        "Stream adapter untuk provider '{}' tidak tersedia",
                        entry.metadata.display_name
                    )
                })
            }
            None => Err(format!("Provider '{}' tidak ditemukan", id)),
        }
    }

    pub fn availability(&self, id: &str) -> ProviderAvailability {
        match self.entries.get(id) {
            Some(entry) => {
                if entry.metadata.available && entry.provider.is_some() {
                    ProviderAvailability::Available
                } else {
                    ProviderAvailability::MissingCredentials
                }
            }
            None => {
                if is_supported_provider(id) {
                    ProviderAvailability::NotRegistered
                } else {
                    ProviderAvailability::UnsupportedProvider
                }
            }
        }
    }

    pub fn is_available(&self, id: &str) -> bool {
        self.availability(id) == ProviderAvailability::Available
    }

    #[allow(dead_code)]
    pub fn metadata(&self, id: &str) -> Option<&ProviderMetadata> {
        self.entries.get(id).map(|entry| &entry.metadata)
    }

    pub fn list_metadata(&self) -> Vec<ProviderMetadata> {
        let mut items: Vec<ProviderMetadata> = SUPPORTED_PROVIDERS
            .iter()
            .filter_map(|id| self.entries.get(*id).map(|e| e.metadata.clone()))
            .collect();

        for (key, entry) in &self.entries {
            if !SUPPORTED_PROVIDERS.contains(&key.as_str()) {
                items.push(entry.metadata.clone());
            }
        }
        items
    }

    pub fn validate_capability(
        &self,
        id: &str,
        capability: ProviderCapability,
    ) -> Result<(), String> {
        let entry = self
            .entries
            .get(id)
            .ok_or_else(|| format!("Provider '{}' tidak ditemukan", id))?;

        if !entry.metadata.capabilities.supports(capability) {
            return Err(format!(
                "Provider '{}' tidak mendukung kapabilitas {:?}",
                entry.metadata.display_name, capability
            ));
        }

        Ok(())
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod registry_tests {
    use super::*;
    use crate::ai::providers::mock::MockProvider;

    struct DummyStreamProvider;

    impl AIProvider for DummyStreamProvider {
        fn name(&self) -> &str {
            "TokenMurah"
        }

        fn generate(
            &self,
            request: AIRequest,
        ) -> Pin<Box<dyn Future<Output = Result<AIResponse, AIError>> + Send + '_>> {
            Box::pin(async move { Ok(AIResponse::new("ok", request.model, "TokenMurah")) })
        }
    }

    impl StreamProvider for DummyStreamProvider {
        fn name(&self) -> &str {
            "TokenMurah"
        }

        fn stream_generate<'a>(
            &'a self,
            request: AIRequest,
            _cancel_token: &'a StreamCancelToken,
            on_chunk: &'a mut (dyn FnMut(&str) -> bool + Send),
        ) -> Pin<Box<dyn Future<Output = Result<AIResponse, AIError>> + Send + 'a>> {
            let _ = on_chunk("ok");
            Box::pin(async move { Ok(AIResponse::new("ok", request.model, "TokenMurah")) })
        }
    }

    #[test]
    fn creates_empty_registry() {
        let registry = ProviderRegistry::new();
        assert!(registry.is_empty());
    }

    #[test]
    fn registers_and_retrieves_provider() {
        let mut registry = ProviderRegistry::new();
        registry
            .register("primary", Arc::new(MockProvider::success()))
            .unwrap();

        let result = registry.get("primary");
        assert!(result.is_ok());
        assert_eq!(result.unwrap().name(), "Mock Provider");
    }

    #[test]
    fn rejects_duplicate_registration() {
        let mut registry = ProviderRegistry::new();
        registry
            .register("primary", Arc::new(MockProvider::success()))
            .unwrap();

        let duplicate = registry.register("primary", Arc::new(MockProvider::success()));
        assert!(duplicate.is_err());
        assert!(duplicate.unwrap_err().contains("sudah terdaftar"));

        let mut full_reg = ProviderRegistry::new();
        full_reg
            .register_streaming(
                PROVIDER_TOKENMURAH,
                "TokenMurah",
                ProviderCapabilities::full(),
                Arc::new(DummyStreamProvider),
            )
            .unwrap();
        assert!(
            full_reg
                .register_unconfigured(
                    PROVIDER_TOKENMURAH,
                    "TokenMurah",
                    ProviderCapabilities::full(),
                )
                .is_err()
        );
    }

    #[test]
    fn returns_error_for_unknown_provider() {
        let registry = ProviderRegistry::new();
        let result = registry.get("unknown");
        assert!(result.is_err());
        assert_eq!(result.err().unwrap(), "Provider 'unknown' tidak ditemukan");
        assert_eq!(
            registry.availability("claude"),
            ProviderAvailability::UnsupportedProvider
        );
    }

    #[test]
    fn checks_provider_availability_for_configured_and_unconfigured() {
        let mut registry = ProviderRegistry::new();
        registry
            .register_streaming(
                PROVIDER_TOKENMURAH,
                "TokenMurah",
                ProviderCapabilities::full(),
                Arc::new(DummyStreamProvider),
            )
            .unwrap();
        registry
            .register_unconfigured(
                PROVIDER_OPENAI,
                "OpenAI Direct",
                ProviderCapabilities::full(),
            )
            .unwrap();

        assert!(registry.is_available(PROVIDER_TOKENMURAH));
        assert_eq!(
            registry.availability(PROVIDER_TOKENMURAH),
            ProviderAvailability::Available
        );
        assert!(!registry.is_available(PROVIDER_OPENAI));
        assert_eq!(
            registry.availability(PROVIDER_OPENAI),
            ProviderAvailability::MissingCredentials
        );
        assert_eq!(
            registry.availability(PROVIDER_GEMINI),
            ProviderAvailability::NotRegistered
        );
        assert!(registry.get(PROVIDER_OPENAI).is_err());
    }

    #[test]
    fn validates_provider_capabilities() {
        let mut registry = ProviderRegistry::new();
        registry
            .register("basic-mock", Arc::new(MockProvider::success()))
            .unwrap();
        registry
            .register_streaming(
                PROVIDER_TOKENMURAH,
                "TokenMurah",
                ProviderCapabilities::full(),
                Arc::new(DummyStreamProvider),
            )
            .unwrap();

        assert!(
            registry
                .validate_capability("basic-mock", ProviderCapability::TextGeneration)
                .is_ok()
        );
        assert!(
            registry
                .validate_capability("basic-mock", ProviderCapability::Streaming)
                .is_err()
        );
        assert!(
            registry
                .validate_capability(PROVIDER_TOKENMURAH, ProviderCapability::Streaming)
                .is_ok()
        );
        assert!(
            registry
                .validate_capability(PROVIDER_TOKENMURAH, ProviderCapability::Cancellation)
                .is_ok()
        );
    }
}
