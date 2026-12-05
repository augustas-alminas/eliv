//! Cloud Managed Agent providers (`claude_managed`, `gemini_managed`).
//!
//! Implements the async start -> poll -> fetch-output -> cancel lifecycle hooks on
//! [`ApiBackendProvider`] so shared transport, secret scrubbing, restart-safe checkpointing,
//! budget caps, and Exit Port validation stay generic in `managed_agent`.

use super::anthropic::anthropic_default_pricing;
use super::gemini::gemini_default_pricing;
use super::{
    ApiBackendProvider, ApiExecutionMode, ApiProviderCapabilities, ApiProviderDescriptor,
    ManagedCostNotice, ManagedOutputResult, ManagedPollResult, ManagedSessionHandle,
    ManagedSessionState, ManagedStartRequest, PreparedHttpRequest, ProviderFieldSpec,
};
use crate::api_client::{
    ANTHROPIC_API_VERSION, ApiClientConfig, ApiClientError, ApiUsage, DEFAULT_ANTHROPIC_BASE_URL,
    DEFAULT_GEMINI_BASE_URL,
};
use crate::catalog::WidgetKind;
use crate::types::EnumOption;
use eliv_core::workflows::{ApiBackendKind, ModelPricing};
use serde_json::{Map, Value, json};

pub const DEFAULT_ANTHROPIC_MANAGED_BETA: &str = "managed-agents-2026-04-01";
pub const ANTHROPIC_MANAGED_SESSION_HOUR_USD: f64 = 0.08;

fn validate_remote_id(remote_id: &str) -> Result<&str, ApiClientError> {
    let trimmed = remote_id.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.contains("..")
    {
        return Err(ApiClientError::InvalidConfig(format!(
            "Invalid managed remote session ID '{remote_id}'"
        )));
    }
    Ok(trimmed)
}

fn config_str<'a>(cfg: &'a ApiClientConfig, key: &str) -> Option<&'a str> {
    cfg.provider_config
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

// ---------------------------------------------------------------------------
// Anthropic Claude Managed Agents (`claude_managed`)
// ---------------------------------------------------------------------------

pub struct ClaudeManagedProvider;

impl ClaudeManagedProvider {
    fn api_base(cfg: &ApiClientConfig) -> String {
        let base = cfg
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_ANTHROPIC_BASE_URL)
            .trim_end_matches('/');
        if base.ends_with("/v1") {
            base.to_string()
        } else {
            format!("{base}/v1")
        }
    }

    fn headers(cfg: &ApiClientConfig) -> Result<Vec<(String, String)>, ApiClientError> {
        let api_key = cfg
            .api_key
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ApiClientError::InvalidConfig("claude_managed backend requires an API key".into())
            })?;
        let beta = config_str(cfg, "anthropic_beta").unwrap_or(DEFAULT_ANTHROPIC_MANAGED_BETA);
        Ok(vec![
            ("x-api-key".to_string(), api_key.to_string()),
            (
                "anthropic-version".to_string(),
                ANTHROPIC_API_VERSION.to_string(),
            ),
            ("anthropic-beta".to_string(), beta.to_string()),
        ])
    }
}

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
            cost_notice: Some(ManagedCostNotice {
                active_session_hour_usd: ANTHROPIC_MANAGED_SESSION_HOUR_USD,
                summary: "Billed at standard Anthropic token rates plus $0.08 per active session-hour (idle wait is free).".to_string(),
            }),
            extra_fields: vec![
                ProviderFieldSpec {
                    id: "agent_id".to_string(),
                    label: "Managed agent ID".to_string(),
                    widget: WidgetKind::Text,
                    doc: "Anthropic Managed Agent ID (e.g. agent_01...); falls back to the node/backend model ID if blank.".to_string(),
                    placeholder: Some("agent_01...".to_string()),
                    default: Some(json!("")),
                    options: vec![],
                },
                ProviderFieldSpec {
                    id: "environment_id".to_string(),
                    label: "Environment ID".to_string(),
                    widget: WidgetKind::Text,
                    doc: "Optional Anthropic cloud sandbox or runtime environment ID (e.g. env_01...).".to_string(),
                    placeholder: Some("env_01...".to_string()),
                    default: Some(json!("")),
                    options: vec![],
                },
                ProviderFieldSpec {
                    id: "anthropic_beta".to_string(),
                    label: "Managed Agents beta header".to_string(),
                    widget: WidgetKind::Text,
                    doc: "anthropic-beta header sent to Managed Agents endpoints.".to_string(),
                    placeholder: Some(DEFAULT_ANTHROPIC_MANAGED_BETA.to_string()),
                    default: Some(json!(DEFAULT_ANTHROPIC_MANAGED_BETA)),
                    options: vec![],
                },
                ProviderFieldSpec {
                    id: "max_session_mins".to_string(),
                    label: "Max session minutes".to_string(),
                    widget: WidgetKind::NumberStepper,
                    doc: "Maximum active cloud session duration before auto-archive (0 = step timeout only).".to_string(),
                    placeholder: Some("15".to_string()),
                    default: Some(json!(15)),
                    options: vec![],
                },
                ProviderFieldSpec {
                    id: "poll_interval_secs".to_string(),
                    label: "Poll interval (s)".to_string(),
                    widget: WidgetKind::NumberStepper,
                    doc: "Seconds between session status polls while awaiting completion.".to_string(),
                    placeholder: Some("3".to_string()),
                    default: Some(json!(3)),
                    options: vec![],
                },
                ProviderFieldSpec {
                    id: "archive_on_complete".to_string(),
                    label: "Archive on completion".to_string(),
                    widget: WidgetKind::BoolToggle,
                    doc: "Automatically archive the remote Anthropic session once the workflow step finishes.".to_string(),
                    placeholder: None,
                    default: Some(json!(true)),
                    options: vec![],
                },
            ],
        }
    }

    fn prepare_managed_start(
        &self,
        cfg: &ApiClientConfig,
        req: &ManagedStartRequest,
    ) -> Result<PreparedHttpRequest, ApiClientError> {
        let headers = Self::headers(cfg)?;
        let agent = config_str(cfg, "agent_id")
            .or_else(|| {
                let m = req.model.trim();
                (!m.is_empty()).then_some(m)
            })
            .ok_or_else(|| {
                ApiClientError::InvalidConfig(
                    "claude_managed requires 'agent_id' in provider_config or a model/agent identifier".into(),
                )
            })?;

        let mut content = Vec::new();
        for img in &req.images {
            content.push(json!({
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": img.mime_type,
                    "data": img.base64_data
                }
            }));
        }
        let combined_text = if req.system_prompt.trim().is_empty() {
            req.prompt.clone()
        } else {
            format!("{}\n\n{}", req.system_prompt.trim(), req.prompt)
        };
        content.push(json!({ "type": "text", "text": combined_text }));

        let mut body = Map::new();
        body.insert("agent".into(), json!(agent));
        if let Some(env_id) = config_str(cfg, "environment_id") {
            body.insert("environment_id".into(), json!(env_id));
        }
        if !req.title.trim().is_empty() {
            body.insert("title".into(), json!(req.title.trim()));
        }
        body.insert(
            "initial_events".into(),
            json!([
                {
                    "type": "user.message",
                    "content": content
                }
            ]),
        );

        let url = format!("{}/sessions", Self::api_base(cfg));
        Ok(PreparedHttpRequest::post(url, headers, Value::Object(body)))
    }

    fn parse_managed_start(&self, body: &Value) -> Result<ManagedSessionHandle, ApiClientError> {
        let remote_id = body
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ApiClientError::InvalidResponse("Anthropic managed session response missing 'id'".into())
            })?
            .to_string();
        let raw_status = body
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("running")
            .to_string();
        let state = map_claude_session_status(&raw_status);
        let initial_output = extract_claude_inline_output(body);
        Ok(ManagedSessionHandle {
            remote_id,
            state,
            raw_status,
            initial_output,
        })
    }

    fn prepare_managed_poll(
        &self,
        cfg: &ApiClientConfig,
        remote_id: &str,
    ) -> Result<PreparedHttpRequest, ApiClientError> {
        let id = validate_remote_id(remote_id)?;
        let headers = Self::headers(cfg)?;
        let url = format!("{}/sessions/{id}", Self::api_base(cfg));
        Ok(PreparedHttpRequest::get(url, headers))
    }

    fn parse_managed_poll(
        &self,
        remote_id: &str,
        body: &Value,
    ) -> Result<ManagedPollResult, ApiClientError> {
        let id = body
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or(remote_id)
            .to_string();
        let raw_status = body
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("running")
            .to_string();
        let state = map_claude_session_status(&raw_status);
        let usage = parse_claude_managed_usage(body.get("usage"));
        let active_duration_ms = parse_claude_active_duration_ms(body.get("usage"));
        let output_text = extract_claude_inline_output(body);
        let error = extract_error_string(body.get("error"));
        let needs_output_fetch = state == ManagedSessionState::Completed && output_text.is_none();

        Ok(ManagedPollResult {
            remote_id: id,
            state,
            raw_status,
            output_text,
            usage,
            active_duration_ms,
            error,
            needs_output_fetch,
            detail: body.get("usage").cloned(),
        })
    }

    fn prepare_managed_output(
        &self,
        cfg: &ApiClientConfig,
        remote_id: &str,
    ) -> Result<Option<PreparedHttpRequest>, ApiClientError> {
        let id = validate_remote_id(remote_id)?;
        let headers = Self::headers(cfg)?;
        let url = format!("{}/sessions/{id}/events", Self::api_base(cfg));
        Ok(Some(PreparedHttpRequest::get(url, headers)))
    }

    fn parse_managed_output(&self, body: &Value) -> Result<ManagedOutputResult, ApiClientError> {
        let events = body
            .get("data")
            .or_else(|| body.get("events"))
            .and_then(Value::as_array)
            .ok_or_else(|| {
                ApiClientError::InvalidResponse(
                    "Anthropic managed events response missing 'data' array".into(),
                )
            })?;

        let mut agent_texts = Vec::new();
        let mut session_error = None;
        let mut event_types = Vec::new();
        let mut usage: Option<ApiUsage> = None;

        for ev in events {
            let ev_type = ev.get("type").and_then(Value::as_str).unwrap_or("unknown");
            if event_types.len() < 40 {
                event_types.push(ev_type.to_string());
            }
            if matches!(ev_type, "agent.message" | "assistant.message") {
                let text = extract_content_text(ev.get("content"));
                if !text.is_empty() {
                    agent_texts.push(text);
                }
            } else if matches!(ev_type, "session.error" | "error") {
                session_error = extract_error_string(ev.get("error"))
                    .or_else(|| ev.get("message").and_then(Value::as_str).map(str::to_string));
            }
            if let Some(u) = ev.get("usage") {
                let parsed = parse_claude_managed_usage(Some(u));
                if parsed.input_tokens > 0 || parsed.output_tokens > 0 {
                    let entry = usage.get_or_insert_with(ApiUsage::default);
                    entry.add(parsed);
                }
            }
        }

        let output_text = agent_texts.join("\n\n");
        Ok(ManagedOutputResult {
            output_text,
            error: session_error,
            usage,
            event_count: events.len(),
            trace_summary: Some(json!({
                "event_count": events.len(),
                "recent_event_types": event_types,
            })),
        })
    }

    fn prepare_managed_cancel(
        &self,
        cfg: &ApiClientConfig,
        remote_id: &str,
    ) -> Result<Option<PreparedHttpRequest>, ApiClientError> {
        let id = validate_remote_id(remote_id)?;
        let headers = Self::headers(cfg)?;
        let url = format!("{}/sessions/{id}/archive", Self::api_base(cfg));
        Ok(Some(PreparedHttpRequest::post(url, headers, json!({}))))
    }

    fn default_pricing(&self, model: &str) -> ModelPricing {
        anthropic_default_pricing(model)
    }
}

fn map_claude_session_status(raw: &str) -> ManagedSessionState {
    match raw.trim().to_ascii_lowercase().as_str() {
        "idle" | "completed" | "succeeded" | "session.status_idle" => ManagedSessionState::Completed,
        "requires_action" | "waiting_for_tool" | "paused" | "awaiting_input" => {
            ManagedSessionState::RequiresAction
        }
        "failed" | "error" | "session.error" => ManagedSessionState::Failed,
        "terminated" | "archived" | "cancelled" | "canceled" => ManagedSessionState::Cancelled,
        _ => ManagedSessionState::Running,
    }
}

fn parse_claude_managed_usage(val: Option<&Value>) -> ApiUsage {
    let Some(u) = val else {
        return ApiUsage::default();
    };
    let input = u
        .get("input_tokens")
        .or_else(|| u.get("total_input_tokens"))
        .and_then(Value::as_i64)
        .unwrap_or(0)
        + u.get("cache_creation_input_tokens")
            .and_then(Value::as_i64)
            .unwrap_or(0)
        + u.get("cache_read_input_tokens")
            .and_then(Value::as_i64)
            .unwrap_or(0);
    let output = u
        .get("output_tokens")
        .or_else(|| u.get("total_output_tokens"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    ApiUsage {
        input_tokens: input,
        output_tokens: output,
    }
}

fn parse_claude_active_duration_ms(val: Option<&Value>) -> u64 {
    let Some(u) = val else {
        return 0;
    };
    if let Some(ms) = u
        .get("active_ms")
        .or_else(|| u.get("active_duration_ms"))
        .and_then(Value::as_u64)
    {
        return ms;
    }
    if let Some(secs) = u
        .get("active_seconds")
        .or_else(|| u.get("active_duration_seconds"))
        .and_then(Value::as_f64)
        && secs > 0.0
    {
        return (secs * 1000.0).ceil() as u64;
    }
    0
}

fn extract_claude_inline_output(body: &Value) -> Option<String> {
    if let Some(text) = body
        .get("output_text")
        .or_else(|| body.get("output"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(text.to_string());
    }
    let text = extract_content_text(body.get("content"));
    (!text.is_empty()).then_some(text)
}

// ---------------------------------------------------------------------------
// Google Gemini Managed Interactions (`gemini_managed`)
// ---------------------------------------------------------------------------

pub struct GeminiManagedProvider;

impl GeminiManagedProvider {
    fn api_base(cfg: &ApiClientConfig) -> String {
        let base = cfg
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_GEMINI_BASE_URL)
            .trim_end_matches('/');
        if base.ends_with("/v1beta") {
            base.to_string()
        } else {
            format!("{base}/v1beta")
        }
    }

    fn headers(cfg: &ApiClientConfig) -> Result<Vec<(String, String)>, ApiClientError> {
        let api_key = cfg
            .api_key
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ApiClientError::InvalidConfig("gemini_managed backend requires an API key".into())
            })?;
        // Strict header-only auth (never query string) to avoid URL/log secret exposure.
        Ok(vec![("x-goog-api-key".to_string(), api_key.to_string())])
    }
}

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
            description: "Cloud-hosted Gemini background interactions & managed agents (async poll/resume).".to_string(),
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
            cost_notice: Some(ManagedCostNotice {
                active_session_hour_usd: 0.0,
                summary: "Billed at Google Gemini API token rates (including background reasoning and tool-use tokens).".to_string(),
            }),
            extra_fields: vec![
                ProviderFieldSpec {
                    id: "agent_name".to_string(),
                    label: "Managed agent name".to_string(),
                    widget: WidgetKind::Text,
                    doc: "Optional Gemini managed agent ID (e.g. deep-research-pro-preview-12-2025). When blank, runs the configured model in background mode.".to_string(),
                    placeholder: Some("deep-research-pro-preview-12-2025".to_string()),
                    default: Some(json!("")),
                    options: vec![],
                },
                ProviderFieldSpec {
                    id: "environment".to_string(),
                    label: "Execution mode".to_string(),
                    widget: WidgetKind::EnumSelect,
                    doc: "Target execution profile for /v1beta/interactions.".to_string(),
                    placeholder: None,
                    default: Some(json!("background")),
                    options: vec![
                        EnumOption::simple("background", "Background interaction"),
                        EnumOption::simple("remote", "Remote managed agent"),
                    ],
                },
                ProviderFieldSpec {
                    id: "thinking_summaries".to_string(),
                    label: "Thinking summaries".to_string(),
                    widget: WidgetKind::EnumSelect,
                    doc: "Include summarized reasoning traces when running a Gemini managed agent.".to_string(),
                    placeholder: None,
                    default: Some(json!("auto")),
                    options: vec![
                        EnumOption::simple("auto", "Auto"),
                        EnumOption::simple("none", "Off"),
                    ],
                },
                ProviderFieldSpec {
                    id: "max_session_mins".to_string(),
                    label: "Max session minutes".to_string(),
                    widget: WidgetKind::NumberStepper,
                    doc: "Maximum background duration before auto-cancel (0 = step timeout only).".to_string(),
                    placeholder: Some("15".to_string()),
                    default: Some(json!(15)),
                    options: vec![],
                },
                ProviderFieldSpec {
                    id: "poll_interval_secs".to_string(),
                    label: "Poll interval (s)".to_string(),
                    widget: WidgetKind::NumberStepper,
                    doc: "Seconds between GET /v1beta/interactions/{id} polls.".to_string(),
                    placeholder: Some("3".to_string()),
                    default: Some(json!(3)),
                    options: vec![],
                },
            ],
        }
    }

    fn prepare_managed_start(
        &self,
        cfg: &ApiClientConfig,
        req: &ManagedStartRequest,
    ) -> Result<PreparedHttpRequest, ApiClientError> {
        let headers = Self::headers(cfg)?;
        let mut body = Map::new();

        if let Some(agent_name) = config_str(cfg, "agent_name") {
            body.insert("agent".into(), json!(agent_name));
            let thinking = config_str(cfg, "thinking_summaries").unwrap_or("auto");
            if thinking != "none" {
                body.insert(
                    "agent_config".into(),
                    json!({ "thinking_summaries": thinking }),
                );
            }
        } else {
            let model = req.model.trim().trim_start_matches("models/");
            if model.is_empty() {
                return Err(ApiClientError::InvalidConfig(
                    "gemini_managed requires either 'agent_name' or a model ID".into(),
                ));
            }
            body.insert("model".into(), json!(model));
        }

        // Background async execution requires store=true on /v1beta/interactions.
        body.insert("background".into(), json!(true));
        body.insert("store".into(), json!(true));

        if !req.system_prompt.trim().is_empty() {
            body.insert("system_instruction".into(), json!(req.system_prompt.trim()));
        }
        if let Some(ref prev_id) = req.previous_remote_id
            && !prev_id.trim().is_empty()
        {
            body.insert("previous_interaction_id".into(), json!(prev_id.trim()));
        }

        if req.images.is_empty() {
            body.insert("input".into(), json!(req.prompt));
        } else {
            let mut parts = Vec::new();
            for img in &req.images {
                parts.push(json!({
                    "type": "image",
                    "mime_type": img.mime_type,
                    "data": img.base64_data
                }));
            }
            parts.push(json!({ "type": "text", "text": req.prompt }));
            body.insert("input".into(), Value::Array(parts));
        }

        let url = format!("{}/interactions", Self::api_base(cfg));
        Ok(PreparedHttpRequest::post(url, headers, Value::Object(body)))
    }

    fn parse_managed_start(&self, body: &Value) -> Result<ManagedSessionHandle, ApiClientError> {
        let remote_id = body
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ApiClientError::InvalidResponse("Gemini interaction response missing 'id'".into())
            })?
            .to_string();
        let raw_status = body
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("in_progress")
            .to_string();
        let state = map_gemini_interaction_status(&raw_status);
        let initial_output = extract_gemini_interaction_output(body);
        Ok(ManagedSessionHandle {
            remote_id,
            state,
            raw_status,
            initial_output,
        })
    }

    fn prepare_managed_poll(
        &self,
        cfg: &ApiClientConfig,
        remote_id: &str,
    ) -> Result<PreparedHttpRequest, ApiClientError> {
        let id = validate_remote_id(remote_id)?;
        let headers = Self::headers(cfg)?;
        let url = format!("{}/interactions/{id}", Self::api_base(cfg));
        Ok(PreparedHttpRequest::get(url, headers))
    }

    fn parse_managed_poll(
        &self,
        remote_id: &str,
        body: &Value,
    ) -> Result<ManagedPollResult, ApiClientError> {
        let id = body
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or(remote_id)
            .to_string();
        let raw_status = body
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("in_progress")
            .to_string();
        let state = map_gemini_interaction_status(&raw_status);
        let output_text = extract_gemini_interaction_output(body);
        let usage = parse_gemini_interaction_usage(body.get("usage"));
        let error = extract_error_string(body.get("error"));
        let step_count = body
            .get("steps")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);

        Ok(ManagedPollResult {
            remote_id: id,
            state,
            raw_status,
            output_text,
            usage,
            active_duration_ms: 0,
            error,
            needs_output_fetch: false,
            detail: Some(json!({ "steps_count": step_count })),
        })
    }

    fn prepare_managed_cancel(
        &self,
        cfg: &ApiClientConfig,
        remote_id: &str,
    ) -> Result<Option<PreparedHttpRequest>, ApiClientError> {
        let id = validate_remote_id(remote_id)?;
        let headers = Self::headers(cfg)?;
        let url = format!("{}/interactions/{id}/cancel", Self::api_base(cfg));
        Ok(Some(PreparedHttpRequest::post(url, headers, json!({}))))
    }

    fn default_pricing(&self, model: &str) -> ModelPricing {
        gemini_default_pricing(model)
    }
}

fn map_gemini_interaction_status(raw: &str) -> ManagedSessionState {
    match raw.trim().to_ascii_lowercase().as_str() {
        "completed" | "succeeded" | "done" => ManagedSessionState::Completed,
        "requires_action" => ManagedSessionState::RequiresAction,
        "failed" | "error" => ManagedSessionState::Failed,
        "cancelled" | "canceled" => ManagedSessionState::Cancelled,
        _ => ManagedSessionState::Running,
    }
}

fn extract_gemini_interaction_output(body: &Value) -> Option<String> {
    if let Some(steps) = body.get("steps").and_then(Value::as_array) {
        let mut parts = Vec::new();
        for step in steps {
            let st_type = step.get("type").and_then(Value::as_str).unwrap_or("");
            if matches!(st_type, "model_output" | "output" | "message") {
                let text = extract_content_text(step.get("content"));
                if !text.is_empty() {
                    parts.push(text);
                }
            }
        }
        if !parts.is_empty() {
            return Some(parts.join("\n\n"));
        }
    }
    if let Some(outputs) = body.get("outputs").and_then(Value::as_array) {
        let text = extract_content_text(Some(&Value::Array(outputs.clone())));
        if !text.is_empty() {
            return Some(text);
        }
    }
    body.get("output_text")
        .or_else(|| body.get("output"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn parse_gemini_interaction_usage(val: Option<&Value>) -> ApiUsage {
    let Some(u) = val else {
        return ApiUsage::default();
    };
    let input = u
        .get("total_input_tokens")
        .or_else(|| u.get("input_tokens"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let output = u
        .get("total_output_tokens")
        .or_else(|| u.get("output_tokens"))
        .and_then(Value::as_i64)
        .unwrap_or(0)
        + u.get("total_thought_tokens")
            .and_then(Value::as_i64)
            .unwrap_or(0)
        + u.get("total_tool_use_tokens")
            .and_then(Value::as_i64)
            .unwrap_or(0);
    ApiUsage {
        input_tokens: input,
        output_tokens: output,
    }
}

// ---------------------------------------------------------------------------
// Shared payload helpers
// ---------------------------------------------------------------------------

fn extract_content_text(val: Option<&Value>) -> String {
    let Some(v) = val else {
        return String::new();
    };
    if let Some(s) = v.as_str() {
        return s.trim().to_string();
    }
    if let Some(arr) = v.as_array() {
        let mut out = Vec::new();
        for item in arr {
            if let Some(s) = item.as_str() {
                if !s.trim().is_empty() {
                    out.push(s.trim().to_string());
                }
            } else if let Some(t) = item.get("text").and_then(Value::as_str)
                && !t.trim().is_empty()
            {
                out.push(t.trim().to_string());
            } else if let Some(nested) = item.get("content") {
                let inner = extract_content_text(Some(nested));
                if !inner.is_empty() {
                    out.push(inner);
                }
            }
        }
        return out.join("\n");
    }
    if let Some(t) = v.get("text").and_then(Value::as_str) {
        return t.trim().to_string();
    }
    String::new()
}

fn extract_error_string(val: Option<&Value>) -> Option<String> {
    let v = val?;
    if let Some(s) = v.as_str() {
        return (!s.trim().is_empty()).then(|| s.trim().to_string());
    }
    if let Some(msg) = v.get("message").and_then(Value::as_str) {
        return (!msg.trim().is_empty()).then(|| msg.trim().to_string());
    }
    if !v.is_null() {
        return Some(v.to_string());
    }
    None
}
