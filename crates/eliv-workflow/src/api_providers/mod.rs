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

use crate::api_client::{
    ApiChatRequest, ApiChatResponse, ApiClientConfig, ApiClientError, ApiUsage, AttachmentImage,
};
use crate::catalog::WidgetKind;
use crate::types::EnumOption;
use eliv_core::workflows::{ApiBackendKind, ModelPricing};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

/// HTTP verb carried by a [`PreparedHttpRequest`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Post,
    Delete,
}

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

/// Provider-declared billing/cost advisory surfaced generically in Settings and Runs UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManagedCostNotice {
    /// Additional active cloud session fee in USD per hour (e.g. `0.08` for Claude Managed Agents).
    pub active_session_hour_usd: f64,
    /// Human-readable billing summary displayed in UI notices.
    pub summary: String,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_notice: Option<ManagedCostNotice>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_fields: Vec<ProviderFieldSpec>,
}

/// Wire HTTP request constructed by an [`ApiBackendProvider`] and executed by shared transport.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedHttpRequest {
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Value>,
}

impl PreparedHttpRequest {
    pub fn post(url: String, headers: Vec<(String, String)>, body: Value) -> Self {
        Self {
            method: HttpMethod::Post,
            url,
            headers,
            body: Some(body),
        }
    }

    pub fn get(url: String, headers: Vec<(String, String)>) -> Self {
        Self {
            method: HttpMethod::Get,
            url,
            headers,
            body: None,
        }
    }
}

/// Normalized launch request for a [`ApiExecutionMode::ManagedAsync`] provider.
#[derive(Debug, Clone)]
pub struct ManagedStartRequest {
    pub model: String,
    pub title: String,
    pub system_prompt: String,
    pub prompt: String,
    pub images: Vec<AttachmentImage>,
    pub previous_remote_id: Option<String>,
    pub max_session_mins: u64,
}

/// Lifecycle state returned by a managed cloud agent start or poll response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManagedSessionState {
    Running,
    Completed,
    RequiresAction,
    Failed,
    Cancelled,
}

/// Initial remote handle returned when starting an async managed session/interaction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagedSessionHandle {
    pub remote_id: String,
    pub state: ManagedSessionState,
    pub raw_status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_output: Option<String>,
}

/// Normalized status payload returned when polling a managed remote session/interaction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManagedPollResult {
    pub remote_id: String,
    pub state: ManagedSessionState,
    pub raw_status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_text: Option<String>,
    pub usage: ApiUsage,
    /// Active execution duration reported by the provider in milliseconds (`0` if omitted).
    pub active_duration_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// True when final output lives on a secondary endpoint (`prepare_managed_output`).
    pub needs_output_fetch: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<Value>,
}

/// Final output fetched from a secondary provider endpoint (e.g. session events log).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManagedOutputResult {
    pub output_text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<ApiUsage>,
    pub event_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_summary: Option<Value>,
}

/// Protocol provider implemented per API backend family.
pub trait ApiBackendProvider: Send + Sync {
    fn kind(&self) -> ApiBackendKind;

    fn descriptor(&self) -> ApiProviderDescriptor;

    fn prepare_chat_request(
        &self,
        _cfg: &ApiClientConfig,
        _req: &ApiChatRequest,
    ) -> Result<PreparedHttpRequest, ApiClientError> {
        Err(ApiClientError::InvalidConfig(format!(
            "Backend kind '{}' does not support direct synchronous chat",
            self.kind().as_str()
        )))
    }

    fn parse_chat_response(&self, _body: &Value) -> Result<ApiChatResponse, ApiClientError> {
        Err(ApiClientError::InvalidConfig(format!(
            "Backend kind '{}' does not support direct synchronous chat",
            self.kind().as_str()
        )))
    }

    fn prepare_managed_start(
        &self,
        _cfg: &ApiClientConfig,
        _req: &ManagedStartRequest,
    ) -> Result<PreparedHttpRequest, ApiClientError> {
        Err(ApiClientError::InvalidConfig(format!(
            "Backend kind '{}' does not support managed async execution",
            self.kind().as_str()
        )))
    }

    fn parse_managed_start(&self, _body: &Value) -> Result<ManagedSessionHandle, ApiClientError> {
        Err(ApiClientError::InvalidConfig(format!(
            "Backend kind '{}' does not support managed async execution",
            self.kind().as_str()
        )))
    }

    fn prepare_managed_poll(
        &self,
        _cfg: &ApiClientConfig,
        _remote_id: &str,
    ) -> Result<PreparedHttpRequest, ApiClientError> {
        Err(ApiClientError::InvalidConfig(format!(
            "Backend kind '{}' does not support managed async polling",
            self.kind().as_str()
        )))
    }

    fn parse_managed_poll(
        &self,
        _remote_id: &str,
        _body: &Value,
    ) -> Result<ManagedPollResult, ApiClientError> {
        Err(ApiClientError::InvalidConfig(format!(
            "Backend kind '{}' does not support managed async polling",
            self.kind().as_str()
        )))
    }

    /// Optional secondary request to retrieve final output/events once a managed session settles.
    fn prepare_managed_output(
        &self,
        _cfg: &ApiClientConfig,
        _remote_id: &str,
    ) -> Result<Option<PreparedHttpRequest>, ApiClientError> {
        Ok(None)
    }

    fn parse_managed_output(&self, _body: &Value) -> Result<ManagedOutputResult, ApiClientError> {
        Err(ApiClientError::InvalidConfig(format!(
            "Backend kind '{}' has no secondary managed output parser",
            self.kind().as_str()
        )))
    }

    /// Optional request to cancel or archive a running remote managed session.
    fn prepare_managed_cancel(
        &self,
        _cfg: &ApiClientConfig,
        _remote_id: &str,
    ) -> Result<Option<PreparedHttpRequest>, ApiClientError> {
        Ok(None)
    }

    fn default_pricing(&self, _model: &str) -> ModelPricing {
        ModelPricing::default()
    }

    /// Computes additional active session-hour fees in whole cents (rounded up when non-zero).
    fn estimate_managed_session_cost_cents(&self, active_duration_ms: u64) -> i64 {
        let rate = self
            .descriptor()
            .cost_notice
            .map(|c| c.active_session_hour_usd)
            .unwrap_or(0.0);
        if rate <= 0.0 || active_duration_ms == 0 {
            return 0;
        }
        let hours = active_duration_ms as f64 / 3_600_000.0;
        let cents = hours * rate * 100.0;
        if cents <= 0.0 {
            0
        } else {
            cents.ceil() as i64
        }
    }

    fn supports_direct_chat(&self) -> bool {
        self.descriptor().execution_mode == ApiExecutionMode::DirectChat
    }

    fn supports_managed_async(&self) -> bool {
        self.descriptor().execution_mode == ApiExecutionMode::ManagedAsync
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
