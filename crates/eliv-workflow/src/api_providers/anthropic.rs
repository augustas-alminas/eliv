//! Official Anthropic Messages API provider (with ephemeral prompt caching and optional beta flags).

use super::{
    ApiBackendProvider, ApiExecutionMode, ApiProviderCapabilities, ApiProviderDescriptor,
    PreparedHttpRequest, ProviderFieldSpec,
};
use crate::api_client::{
    ANTHROPIC_API_VERSION, ApiChatRequest, ApiChatResponse, ApiClientConfig, ApiClientError,
    ApiUsage, ChatMessage, DEFAULT_ANTHROPIC_BASE_URL, DEFAULT_MAX_OUTPUT_TOKENS, ToolCallRequest,
};
use crate::catalog::WidgetKind;
use eliv_core::workflows::{ApiBackendKind, ModelPricing};
use serde_json::{Map, Value, json};

pub struct AnthropicMessagesProvider;

impl ApiBackendProvider for AnthropicMessagesProvider {
    fn kind(&self) -> ApiBackendKind {
        ApiBackendKind::AnthropicMessages
    }

    fn descriptor(&self) -> ApiProviderDescriptor {
        ApiProviderDescriptor {
            kind: ApiBackendKind::AnthropicMessages,
            id: "anthropic_messages".to_string(),
            label: "Anthropic Messages API".to_string(),
            short_label: "Anthropic API".to_string(),
            description: "Official Anthropic Messages API using a paid API key.".to_string(),
            execution_mode: ApiExecutionMode::DirectChat,
            default_base_url: Some(DEFAULT_ANTHROPIC_BASE_URL.to_string()),
            requires_base_url: false,
            requires_api_key: true,
            base_url_placeholder: DEFAULT_ANTHROPIC_BASE_URL.to_string(),
            model_placeholder: "claude-sonnet-4-6".to_string(),
            capabilities: ApiProviderCapabilities {
                vision: true,
                tool_calling: true,
                prompt_caching: true,
                managed_async: false,
                model_discovery: false,
            },
            cost_notice: None,
            extra_fields: vec![
                ProviderFieldSpec {
                    id: "enable_prompt_caching".to_string(),
                    label: "Prompt caching".to_string(),
                    widget: WidgetKind::BoolToggle,
                    doc: "Attach ephemeral cache_control breakpoints to system prompts and tools."
                        .to_string(),
                    placeholder: None,
                    default: Some(json!(true)),
                    options: vec![],
                },
                ProviderFieldSpec {
                    id: "anthropic_beta".to_string(),
                    label: "Anthropic beta header".to_string(),
                    widget: WidgetKind::Text,
                    doc: "Optional comma-separated anthropic-beta header flags.".to_string(),
                    placeholder: Some("prompt-caching-2024-07-31".to_string()),
                    default: Some(json!("")),
                    options: vec![],
                },
            ],
        }
    }

    fn prepare_chat_request(
        &self,
        cfg: &ApiClientConfig,
        req: &ApiChatRequest,
    ) -> Result<PreparedHttpRequest, ApiClientError> {
        let api_key = cfg
            .api_key
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ApiClientError::InvalidConfig(
                    "anthropic_messages backend requires an API key".into(),
                )
            })?;
        let base = cfg
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_ANTHROPIC_BASE_URL)
            .trim_end_matches('/');
        let url = if base.ends_with("/v1/messages") {
            base.to_string()
        } else if base.ends_with("/v1") {
            format!("{base}/messages")
        } else {
            format!("{base}/v1/messages")
        };
        let prompt_caching = cfg
            .provider_config
            .get("enable_prompt_caching")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let body = build_anthropic_body(req, prompt_caching);
        let mut headers = vec![
            ("x-api-key".to_string(), api_key.to_string()),
            (
                "anthropic-version".to_string(),
                ANTHROPIC_API_VERSION.to_string(),
            ),
        ];
        if let Some(beta) = cfg
            .provider_config
            .get("anthropic_beta")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            headers.push(("anthropic-beta".to_string(), beta.to_string()));
        }
        Ok(PreparedHttpRequest::post(url, headers, body))
    }

    fn parse_chat_response(&self, val: &Value) -> Result<ApiChatResponse, ApiClientError> {
        parse_anthropic_response(val)
    }

    fn default_pricing(&self, model: &str) -> ModelPricing {
        anthropic_default_pricing(model)
    }
}

pub(crate) fn anthropic_default_pricing(model: &str) -> ModelPricing {
    let lower = model.to_ascii_lowercase();
    if lower.contains("opus") {
        ModelPricing {
            input_per_mtok_usd: 15.0,
            output_per_mtok_usd: 75.0,
        }
    } else if lower.contains("haiku") {
        ModelPricing {
            input_per_mtok_usd: 0.8,
            output_per_mtok_usd: 4.0,
        }
    } else {
        ModelPricing {
            input_per_mtok_usd: 3.0,
            output_per_mtok_usd: 15.0,
        }
    }
}

fn build_anthropic_body(req: &ApiChatRequest, enable_prompt_caching: bool) -> Value {
    let mut messages: Vec<Value> = Vec::new();
    let mut pending_tool_results: Vec<Value> = Vec::new();

    let flush_tool_results = |pending: &mut Vec<Value>, msgs: &mut Vec<Value>| {
        if !pending.is_empty() {
            msgs.push(json!({ "role": "user", "content": std::mem::take(pending) }));
        }
    };

    for msg in &req.messages {
        match msg {
            ChatMessage::ToolResult(tr) => {
                pending_tool_results.push(json!({
                    "type": "tool_result",
                    "tool_use_id": tr.call_id,
                    "content": tr.content,
                    "is_error": tr.is_error
                }));
            }
            ChatMessage::User { text, images } => {
                flush_tool_results(&mut pending_tool_results, &mut messages);
                let mut blocks = Vec::new();
                for img in images {
                    blocks.push(json!({
                        "type": "image",
                        "source": {
                            "type": "base64",
                            "media_type": img.mime_type,
                            "data": img.base64_data
                        }
                    }));
                }
                blocks.push(json!({ "type": "text", "text": text }));
                messages.push(json!({ "role": "user", "content": blocks }));
            }
            ChatMessage::Assistant { text, tool_calls } => {
                flush_tool_results(&mut pending_tool_results, &mut messages);
                let mut blocks = Vec::new();
                if !text.is_empty() {
                    blocks.push(json!({ "type": "text", "text": text }));
                }
                for tc in tool_calls {
                    blocks.push(json!({
                        "type": "tool_use",
                        "id": tc.id,
                        "name": tc.name,
                        "input": tc.arguments
                    }));
                }
                messages.push(json!({ "role": "assistant", "content": blocks }));
            }
        }
    }
    flush_tool_results(&mut pending_tool_results, &mut messages);

    let mut body = Map::new();
    body.insert("model".into(), json!(req.model));
    body.insert(
        "max_tokens".into(),
        json!(if req.max_tokens > 0 {
            req.max_tokens
        } else {
            DEFAULT_MAX_OUTPUT_TOKENS
        }),
    );
    if !req.system_prompt.trim().is_empty() {
        let mut sys_block = Map::new();
        sys_block.insert("type".into(), json!("text"));
        sys_block.insert("text".into(), json!(req.system_prompt));
        if enable_prompt_caching {
            sys_block.insert("cache_control".into(), json!({ "type": "ephemeral" }));
        }
        body.insert("system".into(), Value::Array(vec![Value::Object(sys_block)]));
    }
    body.insert("messages".into(), Value::Array(messages));

    if !req.tools.is_empty() {
        let last_idx = req.tools.len() - 1;
        let tools: Vec<Value> = req
            .tools
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let mut obj = Map::new();
                obj.insert("name".into(), json!(t.name));
                obj.insert("description".into(), json!(t.description));
                obj.insert("input_schema".into(), t.input_schema.clone());
                if enable_prompt_caching && i == last_idx {
                    obj.insert("cache_control".into(), json!({ "type": "ephemeral" }));
                }
                Value::Object(obj)
            })
            .collect();
        body.insert("tools".into(), Value::Array(tools));
        if let Some(ref forced) = req.force_tool_name {
            body.insert(
                "tool_choice".into(),
                json!({ "type": "tool", "name": forced }),
            );
        } else {
            body.insert("tool_choice".into(), json!({ "type": "auto" }));
        }
    }
    Value::Object(body)
}

fn parse_anthropic_response(val: &Value) -> Result<ApiChatResponse, ApiClientError> {
    let blocks = val
        .get("content")
        .and_then(Value::as_array)
        .ok_or_else(|| ApiClientError::InvalidResponse("missing content array".into()))?;
    let mut texts = Vec::new();
    let mut tool_calls = Vec::new();
    for block in blocks {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => {
                if let Some(t) = block.get("text").and_then(Value::as_str) {
                    texts.push(t);
                }
            }
            Some("tool_use") => {
                let id = block
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let name = block
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let arguments = block.get("input").cloned().unwrap_or_else(|| json!({}));
                if !name.is_empty() {
                    tool_calls.push(ToolCallRequest { id, name, arguments });
                }
            }
            _ => {}
        }
    }

    let usage_obj = val.get("usage");
    let base_in = usage_obj
        .and_then(|u| u.get("input_tokens"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let cache_create = usage_obj
        .and_then(|u| u.get("cache_creation_input_tokens"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let cache_read = usage_obj
        .and_then(|u| u.get("cache_read_input_tokens"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let out_tok = usage_obj
        .and_then(|u| u.get("output_tokens"))
        .and_then(Value::as_i64)
        .unwrap_or(0);

    Ok(ApiChatResponse {
        text: texts.join("\n"),
        tool_calls,
        usage: ApiUsage {
            input_tokens: base_in + cache_create + cache_read,
            output_tokens: out_tok,
        },
        stop_reason: val
            .get("stop_reason")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}
