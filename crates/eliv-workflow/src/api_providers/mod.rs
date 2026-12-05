//! Provider-trait abstraction for API backends (`ApiBackendProvider` + `ApiProviderRegistry`).
//!
//! Mirrors `eliv-providers`'s `HarnessProvider` design: shared transport, secret scrubbing,
//! image loading, tool loops, and cost accounting live once in `api_client` / `api_agent`,
//! while each API protocol implements only what differs (endpoint URL, auth headers,
//! request/response wire mapping, default pricing, capabilities, and provider-specific fields).

pub mod anthropic;
pub mod gemini;
pub mod managed;
pub mod openai_compatible;

use crate::api_client::{ApiChatRequest, ApiChatResponse, ApiClientConfig, ApiClientError};
use crate::catalog::WidgetKind;
use crate::types::EnumOption;
use eliv_core::workflows::{ApiBackendKind, ModelPricing};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

/// How an API backend provider executes agent turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiExecutionMode {
    /// Synchronous request/response chat turns driven by ELIV's local bounded tool loop.
    DirectChat,
    /// Asynchronous cloud-hosted managed agent session (poll/resume lifecycle).
    ManagedAsync,
}

/// Capabilities advertised by an API backend provider to Settings and Studio.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiProviderCapabilities {
    pub vision: bool,
    pub tool_calling: bool,
    pub prompt_caching: bool,
    pub managed_async: bool,
    pub model_discovery: bool,
}

/// Provider-specific optional configuration field rendered dynamically in Settings -> API Backends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderFieldSpec {
    pub id: String,
    pub label: String,
    pub widget: WidgetKind,
    pub doc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<EnumOption>,
}

/// Schema descriptor exposed via `GET /api/workflows/catalog` and `GET /api/api-backends/providers`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApiProviderDescriptor {
    pub kind: ApiBackendKind,
    pub id: String,
    pub label: String,
    pub short_label: String,
    pub description: String,
    pub execution_mode: ApiExecutionMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_base_url: Option<String>,
    pub requires_base_url: bool,
    pub requires_api_key: bool,
    pub base_url_placeholder: String,
    pub model_placeholder: String,
    pub capabilities: ApiProviderCapabilities,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_fields: Vec<ProviderFieldSpec>,
}

/// Wire HTTP request constructed by an [`ApiBackendProvider`] and executed by shared transport.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedHttpRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Value,
}

/// Protocol provider implemented per API backend family.
pub trait ApiBackendProvider: Send + Sync {
    fn kind(&self) -> ApiBackendKind;

    fn descriptor(&self) -> ApiProviderDescriptor;

    fn prepare_chat_request(
        &self,
        cfg: &ApiClientConfig,
        req: &ApiChatRequest,
    ) -> Result<PreparedHttpRequest, ApiClientError>;

    fn parse_chat_response(&self, body: &Value) -> Result<ApiChatResponse, ApiClientError>;

    fn default_pricing(&self, _model: &str) -> ModelPricing {
        ModelPricing::default()
    }

    fn supports_direct_chat(&self) -> bool {
        self.descriptor().execution_mode == ApiExecutionMode::DirectChat
    }

    fn validate_config(
        &self,
        base_url: Option<&str>,
        has_secret: bool,
        _provider_config: &BTreeMap<String, Value>,
    ) -> Result<(), String> {
        let desc = self.descriptor();
        let has_url = base_url.map(str::trim).is_some_and(|s| !s.is_empty());
        if desc.requires_base_url && !has_url {
            return Err(format!("{} backends require base_url", desc.id));
        }
        if desc.requires_api_key && !has_secret {
            return Err(format!("{} backends require an API key credential", desc.id));
        }
        Ok(())
    }
}

/// Ordered registry of available API backend providers.
#[derive(Clone, Default)]
pub struct ApiProviderRegistry {
    providers: Vec<Arc<dyn ApiBackendProvider>>,
}

impl ApiProviderRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers all built-in official API backend providers.
    pub fn with_builtins() -> Self {
        let mut reg = Self::new();
        reg.register(Arc::new(openai_compatible::OpenAiCompatibleProvider));
        reg.register(Arc::new(anthropic::AnthropicMessagesProvider));
        reg.register(Arc::new(gemini::GeminiInteractionsProvider));
        reg.register(Arc::new(managed::ClaudeManagedProvider));
        reg.register(Arc::new(managed::GeminiManagedProvider));
        reg
    }

    /// Registers or replaces a provider matching `provider.kind()`.
    pub fn register(&mut self, provider: Arc<dyn ApiBackendProvider>) {
        if let Some(slot) = self.providers.iter_mut().find(|p| p.kind() == provider.kind()) {
            *slot = provider;
        } else {
            self.providers.push(provider);
        }
    }

    pub fn get(&self, kind: ApiBackendKind) -> Option<Arc<dyn ApiBackendProvider>> {
        self.providers.iter().find(|p| p.kind() == kind).cloned()
    }

    pub fn get_by_id(&self, id: &str) -> Option<Arc<dyn ApiBackendProvider>> {
        ApiBackendKind::parse(id).and_then(|kind| self.get(kind))
    }

    pub fn descriptors(&self) -> Vec<ApiProviderDescriptor> {
        self.providers.iter().map(|p| p.descriptor()).collect()
    }
}
