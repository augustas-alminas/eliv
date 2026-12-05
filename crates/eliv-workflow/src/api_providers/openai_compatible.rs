//! OpenAI-compatible Chat Completions provider (OpenAI, Ollama, vLLM, llama.cpp, etc.).

use super::{
    ApiBackendProvider, ApiExecutionMode, ApiProviderCapabilities, ApiProviderDescriptor,
    PreparedHttpRequest, ProviderFieldSpec,
};
use crate::api_client::{
    ApiChatRequest, ApiChatResponse, ApiClientConfig, ApiClientError, ApiUsage, ChatMessage,
    ToolCallRequest,
};
use crate::catalog::WidgetKind;
use crate::types::EnumOption;
use eliv_core::workflows::ApiBackendKind;
use serde_json::{Map, Value, json};

pub struct OpenAiCompatibleProvider;

impl ApiBackendProvider for OpenAiCompatibleProvider {
    fn kind(&self) -> ApiBackendKind {
        ApiBackendKind::OpenaiCompatible
    }

    fn descriptor(&self) -> ApiProviderDescriptor {
        ApiProviderDescriptor {
            kind: ApiBackendKind::OpenaiCompatible,
            id: "openai_compatible".to_string(),
            label: "OpenAI-compatible (OpenAI / Ollama / vLLM / llama.cpp)".to_string(),
            short_label: "OpenAI-compatible".to_string(),
            description: "Local or hosted OpenAI Chat Completions API endpoint.".to_string(),
            execution_mode: ApiExecutionMode::DirectChat,
            default_base_url: None,
            requires_base_url: true,
            requires_api_key: false,
            base_url_placeholder: "http://localhost:8000/v1".to_string(),
            model_placeholder: "model-id".to_string(),
            capabilities: ApiProviderCapabilities {
                vision: true,
                tool_calling: true,
                prompt_caching: false,
                managed_async: false,
                model_discovery: true,
            },
            cost_notice: None,
            extra_fields: vec![ProviderFieldSpec {
                id: "reasoning_effort".to_string(),
                label: "Reasoning effort".to_string(),
                widget: WidgetKind::EnumSelect,
                doc: "Optional reasoning_effort hint for models that support it (blank omits field)."
                    .to_string(),
                placeholder: None,
                default: Some(json!("")),
                options: vec![
                    EnumOption::simple("", "Default (omit)"),
                    EnumOption::simple("low", "Low"),
                    EnumOption::simple("medium", "Medium"),
                    EnumOption::simple("high", "High"),
                ],
            }],
        }
    }

    fn prepare_chat_request(
        &self,
        cfg: &ApiClientConfig,
        req: &ApiChatRequest,
    ) -> Result<PreparedHttpRequest, ApiClientError> {
        let base = cfg
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ApiClientError::InvalidConfig("openai_compatible backend requires base_url".into())
            })?;
        let url = openai_completions_url(base);
        let body = build_openai_body(req, &cfg.provider_config);

        let mut headers = Vec::new();
        if let Some(ref key) = cfg.api_key
            && !key.is_empty()
        {
            headers.push(("authorization".to_string(), format!("Bearer {key}")));
        }
        Ok(PreparedHttpRequest::post(url, headers, body))
    }

    fn parse_chat_response(&self, val: &Value) -> Result<ApiChatResponse, ApiClientError> {
        parse_openai_response(val)
    }
}

fn openai_completions_url(base: &str) -> String {
    let clean = base.trim().trim_end_matches('/');
    if clean.ends_with("/chat/completions") {
        clean.to_string()
    } else if clean.ends_with("/v1") {
        format!("{clean}/chat/completions")
    } else {
        format!("{clean}/v1/chat/completions")
    }
}

fn build_openai_body(
    req: &ApiChatRequest,
    provider_config: &std::collections::BTreeMap<String, Value>,
) -> Value {
    let mut messages = Vec::new();
    if !req.system_prompt.trim().is_empty() {
        messages.push(json!({ "role": "system", "content": req.system_prompt }));
    }
    for msg in &req.messages {
        match msg {
            ChatMessage::User { text, images } => {
                if images.is_empty() {
                    messages.push(json!({ "role": "user", "content": text }));
                } else {
                    let mut parts = vec![json!({ "type": "text", "text": text })];
                    for img in images {
                        parts.push(json!({
                            "type": "image_url",
                            "image_url": {
                                "url": format!("data:{};base64,{}", img.mime_type, img.base64_data)
                            }
                        }));
                    }
                    messages.push(json!({ "role": "user", "content": parts }));
                }
            }
            ChatMessage::Assistant { text, tool_calls } => {
                let mut obj = Map::new();
                obj.insert("role".into(), json!("assistant"));
                if !text.is_empty() {
                    obj.insert("content".into(), json!(text));
                } else {
                    obj.insert("content".into(), Value::Null);
                }
                if !tool_calls.is_empty() {
                    let calls: Vec<Value> = tool_calls
                        .iter()
                        .map(|tc| {
                            json!({
                                "id": tc.id,
                                "type": "function",
                                "function": {
                                    "name": tc.name,
                                    "arguments": serde_json::to_string(&tc.arguments).unwrap_or_else(|_| "{}".to_string())
                                }
                            })
                        })
                        .collect();
                    obj.insert("tool_calls".into(), Value::Array(calls));
                }
                messages.push(Value::Object(obj));
            }
            ChatMessage::ToolResult(tr) => {
                messages.push(json!({
                    "role": "tool",
                    "tool_call_id": tr.call_id,
                    "content": tr.content
                }));
            }
        }
    }

    let mut body = Map::new();
    body.insert("model".into(), json!(req.model));
    body.insert("messages".into(), Value::Array(messages));
    if req.max_tokens > 0 {
        body.insert("max_tokens".into(), json!(req.max_tokens));
    }
    if let Some(effort) = provider_config
        .get("reasoning_effort")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        body.insert("reasoning_effort".into(), json!(effort));
    }
    if !req.tools.is_empty() {
        let tools: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.input_schema
                    }
                })
            })
            .collect();
        body.insert("tools".into(), Value::Array(tools));
        if let Some(ref forced) = req.force_tool_name {
            body.insert(
                "tool_choice".into(),
                json!({ "type": "function", "function": { "name": forced } }),
            );
        } else {
            body.insert("tool_choice".into(), json!("auto"));
        }
    }
    Value::Object(body)
}

fn parse_openai_response(val: &Value) -> Result<ApiChatResponse, ApiClientError> {
    let choice = val
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .ok_or_else(|| ApiClientError::InvalidResponse("missing choices[0]".into()))?;
    let message = choice
        .get("message")
        .ok_or_else(|| ApiClientError::InvalidResponse("missing choices[0].message".into()))?;

    let text = match message.get("content") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    };

    let mut tool_calls = Vec::new();
    if let Some(calls) = message.get("tool_calls").and_then(Value::as_array) {
        for (idx, tc) in calls.iter().enumerate() {
            let id = tc
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("call_{idx}"));
            let func = tc.get("function").unwrap_or(tc);
            let name = func
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let arguments = match func.get("arguments") {
                Some(Value::String(s)) => {
                    serde_json::from_str(s).unwrap_or_else(|_| json!({ "raw": s }))
                }
                Some(other) => other.clone(),
                None => json!({}),
            };
            if !name.is_empty() {
                tool_calls.push(ToolCallRequest { id, name, arguments });
            }
        }
    }

    let usage_obj = val.get("usage");
    let usage = ApiUsage {
        input_tokens: usage_obj
            .and_then(|u| u.get("prompt_tokens"))
            .and_then(Value::as_i64)
            .unwrap_or(0),
        output_tokens: usage_obj
            .and_then(|u| u.get("completion_tokens"))
            .and_then(Value::as_i64)
            .unwrap_or(0),
    };
    let stop_reason = choice
        .get("finish_reason")
        .and_then(Value::as_str)
        .map(str::to_string);

    Ok(ApiChatResponse {
        text,
        tool_calls,
        usage,
        stop_reason,
    })
}
