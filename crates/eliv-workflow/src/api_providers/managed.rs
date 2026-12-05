//! Cloud Managed Agent provider descriptors (`claude_managed`, `gemini_managed`).
//!
//! These declare the async managed-session contract and provider-specific fields upfront
//! so the Phase 2B managed-agent `StepRunner` plugs straight into [`ApiProviderRegistry`].

use super::anthropic::anthropic_default_pricing;
use super::gemini::gemini_default_pricing;
use super::{
    ApiBackendProvider, ApiExecutionMode, ApiProviderCapabilities, ApiProviderDescriptor,
    PreparedHttpRequest, ProviderFieldSpec,
};
use crate::api_client::{
    ApiChatRequest, ApiChatResponse, ApiClientConfig, ApiClientError, DEFAULT_ANTHROPIC_BASE_URL,
    DEFAULT_GEMINI_BASE_URL,
};
use crate::catalog::WidgetKind;
use crate::types::EnumOption;
use eliv_core::workflows::{ApiBackendKind, ModelPricing};
use serde_json::{Value, json};

pub struct ClaudeManagedProvider;

impl ApiBackendProvider for ClaudeManagedProvider {
    fn kind(&self) -> ApiBackendKind {
        ApiBackendKind::ClaudeManaged
    }

    fn descriptor(&self) -> ApiProviderDescriptor {
        ApiProviderDescriptor {
            kind: ApiBackendKind::ClaudeManaged,
            id: "claude_managed".to_string(),
            label: "Anthropic Managed Agents".to_string(),
            short_label: "Claude Managed".to_string(),
            description: "Cloud-hosted Anthropic Managed Agent sessions (async poll/resume)."
                .to_string(),
            execution_mode: ApiExecutionMode::ManagedAsync,
            default_base_url: Some(DEFAULT_ANTHROPIC_BASE_URL.to_string()),
            requires_base_url: false,
            requires_api_key: true,
            base_url_placeholder: DEFAULT_ANTHROPIC_BASE_URL.to_string(),
            model_placeholder: "claude-sonnet-4-6".to_string(),
            capabilities: ApiProviderCapabilities {
                vision: true,
                tool_calling: true,
                prompt_caching: true,
                managed_async: true,
                model_discovery: false,
            },
            extra_fields: vec![ProviderFieldSpec {
                id: "max_session_mins".to_string(),
                label: "Max session minutes".to_string(),
                widget: WidgetKind::NumberStepper,
                doc: "Maximum cloud session duration before auto-cancel (0 = provider default)."
                    .to_string(),
                placeholder: Some("15".to_string()),
                default: Some(json!(15)),
                options: vec![],
            }],
        }
    }

    fn prepare_chat_request(
        &self,
        _cfg: &ApiClientConfig,
        _req: &ApiChatRequest,
    ) -> Result<PreparedHttpRequest, ApiClientError> {
        Err(ApiClientError::InvalidConfig(
            "Backend kind 'claude_managed' uses managed async execution rather than direct chat"
                .into(),
        ))
    }

    fn parse_chat_response(&self, _body: &Value) -> Result<ApiChatResponse, ApiClientError> {
        Err(ApiClientError::InvalidConfig(
            "Backend kind 'claude_managed' uses managed async execution rather than direct chat"
                .into(),
        ))
    }

    fn default_pricing(&self, model: &str) -> ModelPricing {
        anthropic_default_pricing(model)
    }
}

pub struct GeminiManagedProvider;

impl ApiBackendProvider for GeminiManagedProvider {
    fn kind(&self) -> ApiBackendKind {
        ApiBackendKind::GeminiManaged
    }

    fn descriptor(&self) -> ApiProviderDescriptor {
        ApiProviderDescriptor {
            kind: ApiBackendKind::GeminiManaged,
            id: "gemini_managed".to_string(),
            label: "Google Gemini Managed Interactions".to_string(),
            short_label: "Gemini Managed".to_string(),
            description: "Cloud-hosted Gemini remote background interactions (async poll/resume)."
                .to_string(),
            execution_mode: ApiExecutionMode::ManagedAsync,
            default_base_url: Some(DEFAULT_GEMINI_BASE_URL.to_string()),
            requires_base_url: false,
            requires_api_key: true,
            base_url_placeholder: DEFAULT_GEMINI_BASE_URL.to_string(),
            model_placeholder: "gemini-2.5-pro".to_string(),
            capabilities: ApiProviderCapabilities {
                vision: true,
                tool_calling: true,
                prompt_caching: false,
                managed_async: true,
                model_discovery: false,
            },
            extra_fields: vec![ProviderFieldSpec {
                id: "environment".to_string(),
                label: "Execution environment".to_string(),
                widget: WidgetKind::EnumSelect,
                doc: "Target execution environment for background Gemini interactions.".to_string(),
                placeholder: None,
                default: Some(json!("remote")),
                options: vec![
                    EnumOption::simple("remote", "Remote (cloud sandbox)"),
                    EnumOption::simple("background", "Background only"),
                ],
            }],
        }
    }

    fn prepare_chat_request(
        &self,
        _cfg: &ApiClientConfig,
        _req: &ApiChatRequest,
    ) -> Result<PreparedHttpRequest, ApiClientError> {
        Err(ApiClientError::InvalidConfig(
            "Backend kind 'gemini_managed' uses managed async execution rather than direct chat"
                .into(),
        ))
    }

    fn parse_chat_response(&self, _body: &Value) -> Result<ApiChatResponse, ApiClientError> {
        Err(ApiClientError::InvalidConfig(
            "Backend kind 'gemini_managed' uses managed async execution rather than direct chat"
                .into(),
        ))
    }

    fn default_pricing(&self, model: &str) -> ModelPricing {
        gemini_default_pricing(model)
    }
}
