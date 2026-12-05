//! Official Google Gemini API provider (strict header auth, optional thinking budget).

use super::{
    ApiBackendProvider, ApiExecutionMode, ApiProviderCapabilities, ApiProviderDescriptor,
    PreparedHttpRequest, ProviderFieldSpec,
};
use crate::api_client::{
    ApiChatRequest, ApiChatResponse, ApiClientConfig, ApiClientError, ApiUsage, ChatMessage,
    DEFAULT_GEMINI_BASE_URL, ToolCallRequest,
};
use crate::catalog::WidgetKind;
use eliv_core::workflows::{ApiBackendKind, ModelPricing};
use serde_json::{Map, Value, json};

pub struct GeminiInteractionsProvider;

impl ApiBackendProvider for GeminiInteractionsProvider {
    fn kind(&self) -> ApiBackendKind {
        ApiBackendKind::GeminiInteractions
    }

    fn descriptor(&self) -> ApiProviderDescriptor {
        ApiProviderDescriptor {
            kind: ApiBackendKind::GeminiInteractions,
            id: "gemini_interactions".to_string(),
            label: "Google Gemini API".to_string(),
            short_label: "Gemini API".to_string(),
            description: "Official Google Gemini API using header-based API key authentication."
                .to_string(),
            execution_mode: ApiExecutionMode::DirectChat,
            default_base_url: Some(DEFAULT_GEMINI_BASE_URL.to_string()),
            requires_base_url: false,
            requires_api_key: true,
            base_url_placeholder: DEFAULT_GEMINI_BASE_URL.to_string(),
            model_placeholder: "gemini-2.5-pro".to_string(),
            capabilities: ApiProviderCapabilities {
                vision: true,
                tool_calling: true,
                prompt_caching: false,
                managed_async: false,
                model_discovery: false,
            },
            cost_notice: None,
            extra_fields: vec![ProviderFieldSpec {
                id: "thinking_budget".to_string(),
                label: "Thinking budget".to_string(),
                widget: WidgetKind::NumberStepper,
                doc: "Optional thinking token budget (0 uses model default).".to_string(),
                placeholder: Some("0".to_string()),
                default: Some(json!(0)),
                options: vec![],
            }],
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
                    "gemini_interactions backend requires an API key".into(),
                )
            })?;
        let base = cfg
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_GEMINI_BASE_URL)
            .trim_end_matches('/');
        let model = req.model.trim().trim_start_matches("models/");
        let url = if base.ends_with("/v1beta") {
            format!("{base}/models/{model}:generateContent")
        } else {
            format!("{base}/v1beta/models/{model}:generateContent")
        };
        let body = build_gemini_body(req, &cfg.provider_config);

        // Pass API key strictly via header (never URL query parameter) to prevent log leakage.
        let headers = vec![("x-goog-api-key".to_string(), api_key.to_string())];
        Ok(PreparedHttpRequest::post(url, headers, body))
    }

    fn parse_chat_response(&self, val: &Value) -> Result<ApiChatResponse, ApiClientError> {
        parse_gemini_response(val)
    }

    fn default_pricing(&self, model: &str) -> ModelPricing {
        gemini_default_pricing(model)
    }
}

pub(crate) fn gemini_default_pricing(model: &str) -> ModelPricing {
    let lower = model.to_ascii_lowercase();
    if lower.contains("flash") {
        ModelPricing {
            input_per_mtok_usd: 0.3,
            output_per_mtok_usd: 2.5,
        }
    } else {
        ModelPricing {
            input_per_mtok_usd: 1.25,
            output_per_mtok_usd: 10.0,
        }
    }
}

fn build_gemini_body(
    req: &ApiChatRequest,
    provider_config: &std::collections::BTreeMap<String, Value>,
) -> Value {
    let mut contents: Vec<Value> = Vec::new();
    let mut pending_fn_resps: Vec<Value> = Vec::new();

    let flush_fn = |pending: &mut Vec<Value>, list: &mut Vec<Value>| {
        if !pending.is_empty() {
            list.push(json!({ "role": "user", "parts": std::mem::take(pending) }));
        }
    };

    for msg in &req.messages {
        match msg {
            ChatMessage::ToolResult(tr) => {
                let parsed_resp: Value = serde_json::from_str(&tr.content)
                    .unwrap_or_else(|_| json!({ "output": tr.content }));
                let response_obj = if parsed_resp.is_object() {
                    parsed_resp
                } else {
                    json!({ "result": parsed_resp })
                };
                pending_fn_resps.push(json!({
                    "functionResponse": {
                        "name": tr.name,
                        "response": response_obj
                    }
                }));
            }
            ChatMessage::User { text, images } => {
                flush_fn(&mut pending_fn_resps, &mut contents);
                let mut parts = Vec::new();
                for img in images {
                    parts.push(json!({
                        "inlineData": {
                            "mimeType": img.mime_type,
                            "data": img.base64_data
                        }
                    }));
                }
                parts.push(json!({ "text": text }));
                contents.push(json!({ "role": "user", "parts": parts }));
            }
            ChatMessage::Assistant { text, tool_calls } => {
                flush_fn(&mut pending_fn_resps, &mut contents);
                let mut parts = Vec::new();
                if !text.is_empty() {
                    parts.push(json!({ "text": text }));
                }
                for tc in tool_calls {
                    parts.push(json!({
                        "functionCall": {
                            "name": tc.name,
                            "args": tc.arguments
                        }
                    }));
                }
                contents.push(json!({ "role": "model", "parts": parts }));
            }
        }
    }
    flush_fn(&mut pending_fn_resps, &mut contents);

    let mut body = Map::new();
    if !req.system_prompt.trim().is_empty() {
        body.insert(
            "systemInstruction".into(),
            json!({ "parts": [{ "text": req.system_prompt }] }),
        );
    }
    body.insert("contents".into(), Value::Array(contents));

    let mut gen_cfg = Map::new();
    if req.max_tokens > 0 {
        gen_cfg.insert("maxOutputTokens".into(), json!(req.max_tokens));
    }
    if let Some(budget) = provider_config
        .get("thinking_budget")
        .and_then(Value::as_i64)
        .filter(|&n| n > 0)
    {
        gen_cfg.insert("thinkingConfig".into(), json!({ "thinkingBudget": budget }));
    }
    if !gen_cfg.is_empty() {
        body.insert("generationConfig".into(), Value::Object(gen_cfg));
    }

    if !req.tools.is_empty() {
        let decls: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.input_schema
                })
            })
            .collect();
        body.insert("tools".into(), json!([{ "functionDeclarations": decls }]));
        if let Some(ref forced) = req.force_tool_name {
            body.insert(
                "toolConfig".into(),
                json!({
                    "functionCallingConfig": {
                        "mode": "ANY",
                        "allowedFunctionNames": [forced]
                    }
                }),
            );
        } else {
            body.insert(
                "toolConfig".into(),
                json!({ "functionCallingConfig": { "mode": "AUTO" } }),
            );
        }
    }
    Value::Object(body)
}

fn parse_gemini_response(val: &Value) -> Result<ApiChatResponse, ApiClientError> {
    let cand = val
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .ok_or_else(|| ApiClientError::InvalidResponse("missing candidates[0]".into()))?;
    let parts = cand
        .get("content")
        .and_then(|c| c.get("parts"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut texts = Vec::new();
    let mut tool_calls = Vec::new();
    for (idx, part) in parts.iter().enumerate() {
        if let Some(t) = part.get("text").and_then(Value::as_str) {
            texts.push(t.to_string());
        }
        if let Some(fc) = part.get("functionCall") {
            let name = fc
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let arguments = fc.get("args").cloned().unwrap_or_else(|| json!({}));
            if !name.is_empty() {
                tool_calls.push(ToolCallRequest {
                    id: format!("gemini_call_{idx}"),
                    name,
                    arguments,
                });
            }
        }
    }

    let meta = val.get("usageMetadata");
    let usage = ApiUsage {
        input_tokens: meta
            .and_then(|m| m.get("promptTokenCount"))
            .and_then(Value::as_i64)
            .unwrap_or(0),
        output_tokens: meta
            .and_then(|m| m.get("candidatesTokenCount"))
            .and_then(Value::as_i64)
            .unwrap_or(0),
    };

    Ok(ApiChatResponse {
        text: texts.join("\n"),
        tool_calls,
        usage,
        stop_reason: cand
            .get("finishReason")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}
