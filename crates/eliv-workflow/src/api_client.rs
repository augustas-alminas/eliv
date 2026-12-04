//! Official Direct API HTTP clients for Spark (OpenAI-compatible), Anthropic Messages API,
//! and Google Gemini API.
//!
//! Strictly uses paid/local direct API keys (`{{secret.NAME}}` / `env:VAR`), never replays
//! consumer OAuth tokens, supports multimodal image attachments, and scrubs all resolved keys
//! from error messages.

use crate::engine::BoxFuture;
use base64::Engine;
use eliv_core::workflows::{ApiBackendKind, ModelPricing, SecretScrubber};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use thiserror::Error;

pub const DEFAULT_ANTHROPIC_BASE_URL: &str = "https://api.anthropic.com";
pub const DEFAULT_GEMINI_BASE_URL: &str = "https://generativelanguage.googleapis.com";
pub const ANTHROPIC_API_VERSION: &str = "2023-06-01";
pub const MAX_IMAGE_ATTACHMENT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_IMAGE_ATTACHMENTS: usize = 8;
pub const DEFAULT_API_TIMEOUT_SECS: u64 = 180;
pub const DEFAULT_MAX_OUTPUT_TOKENS: u32 = 4096;

#[derive(Debug, Error)]
pub enum ApiClientError {
    #[error("invalid API backend configuration: {0}")]
    InvalidConfig(String),

    #[error("HTTP request failed: {0}")]
    Transport(String),

    #[error("API returned HTTP {status}: {body}")]
    HttpStatus { status: u16, body: String },

    #[error("invalid API response payload: {0}")]
    InvalidResponse(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentImage {
    pub mime_type: String,
    pub base64_data: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCallRequest {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolResultMessage {
    pub call_id: String,
    pub name: String,
    pub content: String,
    pub is_error: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ChatMessage {
    User {
        text: String,
        images: Vec<AttachmentImage>,
    },
    Assistant {
        text: String,
        tool_calls: Vec<ToolCallRequest>,
    },
    ToolResult(ToolResultMessage),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiUsage {
    pub input_tokens: i64,
    pub output_tokens: i64,
}

impl ApiUsage {
    pub fn add(&mut self, other: ApiUsage) {
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
    }
}

#[derive(Debug, Clone)]
pub struct ApiChatRequest {
    pub model: String,
    pub system_prompt: String,
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<ToolSpec>,
    pub force_tool_name: Option<String>,
    pub max_tokens: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ApiChatResponse {
    pub text: String,
    pub tool_calls: Vec<ToolCallRequest>,
    pub usage: ApiUsage,
    pub stop_reason: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ApiClientConfig {
    pub kind: ApiBackendKind,
    pub base_url: Option<String>,
    pub api_key: Option<String>,
    pub timeout_secs: u64,
}

fn ensure_tls_provider() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// Builds a shared `reqwest::Client` using pure-Rust `rustls` + `ring`.
pub fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client, ApiClientError> {
    ensure_tls_provider();
    let mut builder = reqwest::Client::builder()
        .user_agent(concat!("eliv/", env!("CARGO_PKG_VERSION")));
    if timeout_secs > 0 {
        builder = builder.timeout(Duration::from_secs(timeout_secs));
    }
    builder
        .build()
        .map_err(|e| ApiClientError::Transport(e.to_string()))
}

/// Pluggable JSON POST transport (real `reqwest::Client` in production, deterministic mock in tests).
pub trait ApiHttpTransport: Send + Sync {
    fn post_json<'a>(
        &'a self,
        url: &'a str,
        headers: &'a [(String, String)],
        body: &'a Value,
    ) -> BoxFuture<'a, Result<(u16, String), String>>;
}

impl ApiHttpTransport for reqwest::Client {
    fn post_json<'a>(
        &'a self,
        url: &'a str,
        headers: &'a [(String, String)],
        body: &'a Value,
    ) -> BoxFuture<'a, Result<(u16, String), String>> {
        Box::pin(async move {
            let mut builder = self.post(url);
            for (k, v) in headers {
                builder = builder.header(k.as_str(), v.as_str());
            }
            let resp = builder.json(body).send().await.map_err(|e| e.to_string())?;
            let status = resp.status().as_u16();
            let text = resp.text().await.map_err(|e| e.to_string())?;
            Ok((status, text))
        })
    }
}

#[derive(Clone)]
pub struct DirectApiClient {
    transport: Arc<dyn ApiHttpTransport>,
}

impl DirectApiClient {
    pub fn new(timeout_secs: u64) -> Result<Self, ApiClientError> {
        Ok(Self {
            transport: Arc::new(build_http_client(timeout_secs)?),
        })
    }

    pub fn from_client(http: reqwest::Client) -> Self {
        Self {
            transport: Arc::new(http),
        }
    }

    pub fn from_transport(transport: Arc<dyn ApiHttpTransport>) -> Self {
        Self { transport }
    }

    pub async fn chat(
        &self,
        cfg: &ApiClientConfig,
        req: &ApiChatRequest,
        scrubber: &SecretScrubber,
    ) -> Result<ApiChatResponse, ApiClientError> {
        match cfg.kind {
            ApiBackendKind::OpenaiCompatible => self.chat_openai(cfg, req, scrubber).await,
            ApiBackendKind::AnthropicMessages => self.chat_anthropic(cfg, req, scrubber).await,
            ApiBackendKind::GeminiInteractions => self.chat_gemini(cfg, req, scrubber).await,
            ApiBackendKind::ClaudeManaged | ApiBackendKind::GeminiManaged => {
                Err(ApiClientError::InvalidConfig(format!(
                    "Backend kind '{}' uses managed async execution rather than direct chat",
                    cfg.kind.as_str()
                )))
            }
        }
    }

    async fn chat_openai(
        &self,
        cfg: &ApiClientConfig,
        req: &ApiChatRequest,
        scrubber: &SecretScrubber,
    ) -> Result<ApiChatResponse, ApiClientError> {
        let base = cfg
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ApiClientError::InvalidConfig("openai_compatible backend requires base_url".into())
            })?;
        let url = openai_completions_url(base);
        let body = build_openai_body(req);

        let mut headers = Vec::new();
        if let Some(ref key) = cfg.api_key
            && !key.is_empty()
        {
            headers.push(("authorization".to_string(), format!("Bearer {key}")));
        }
        let val = send_json_request(&*self.transport, &url, &headers, &body, scrubber).await?;
        parse_openai_response(&val)
    }

    async fn chat_anthropic(
        &self,
        cfg: &ApiClientConfig,
        req: &ApiChatRequest,
        scrubber: &SecretScrubber,
    ) -> Result<ApiChatResponse, ApiClientError> {
        let api_key = cfg
            .api_key
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ApiClientError::InvalidConfig("anthropic_messages backend requires an API key".into())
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
        let body = build_anthropic_body(req);
        let headers = vec![
            ("x-api-key".to_string(), api_key.to_string()),
            ("anthropic-version".to_string(), ANTHROPIC_API_VERSION.to_string()),
        ];
        let val = send_json_request(&*self.transport, &url, &headers, &body, scrubber).await?;
        parse_anthropic_response(&val)
    }

    async fn chat_gemini(
        &self,
        cfg: &ApiClientConfig,
        req: &ApiChatRequest,
        scrubber: &SecretScrubber,
    ) -> Result<ApiChatResponse, ApiClientError> {
        let api_key = cfg
            .api_key
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ApiClientError::InvalidConfig("gemini_interactions backend requires an API key".into())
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
        let body = build_gemini_body(req);

        // Pass API key strictly via header (never URL query parameter) to prevent log leakage.
        let headers = vec![("x-goog-api-key".to_string(), api_key.to_string())];
        let val = send_json_request(&*self.transport, &url, &headers, &body, scrubber).await?;
        parse_gemini_response(&val)
    }
}

async fn send_json_request(
    transport: &dyn ApiHttpTransport,
    url: &str,
    headers: &[(String, String)],
    body: &Value,
    scrubber: &SecretScrubber,
) -> Result<Value, ApiClientError> {
    let (status, raw_text) = transport
        .post_json(url, headers, body)
        .await
        .map_err(|e| ApiClientError::Transport(scrubber.scrub_str(&e)))?;
    if !(200..300).contains(&status) {
        let truncated: String = raw_text.chars().take(1200).collect();
        return Err(ApiClientError::HttpStatus {
            status,
            body: scrubber.scrub_str(&truncated),
        });
    }
    serde_json::from_str(&raw_text)
        .map_err(|e| ApiClientError::InvalidResponse(scrubber.scrub_str(&e.to_string())))
}

// ---------------------------------------------------------------------------
// OpenAI-compatible (Spark) serialization & parsing
// ---------------------------------------------------------------------------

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

fn build_openai_body(req: &ApiChatRequest) -> Value {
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
                Some(Value::String(s)) => serde_json::from_str(s).unwrap_or_else(|_| json!({ "raw": s })),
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

// ---------------------------------------------------------------------------
// Anthropic Messages API serialization & parsing
// ---------------------------------------------------------------------------

fn build_anthropic_body(req: &ApiChatRequest) -> Value {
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
        json!(if req.max_tokens > 0 { req.max_tokens } else { DEFAULT_MAX_OUTPUT_TOKENS }),
    );
    if !req.system_prompt.trim().is_empty() {
        body.insert(
            "system".into(),
            json!([{
                "type": "text",
                "text": req.system_prompt,
                "cache_control": { "type": "ephemeral" }
            }]),
        );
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
                if i == last_idx {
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

// ---------------------------------------------------------------------------
// Google Gemini API serialization & parsing
// ---------------------------------------------------------------------------

fn build_gemini_body(req: &ApiChatRequest) -> Value {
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
    if req.max_tokens > 0 {
        body.insert(
            "generationConfig".into(),
            json!({ "maxOutputTokens": req.max_tokens }),
        );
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

// ---------------------------------------------------------------------------
// Image attachments & cost accounting
// ---------------------------------------------------------------------------

/// Loads image files from local attachment paths for multimodal vision calls (PNG/JPEG/GIF/WebP).
pub fn load_image_attachments(paths: &[String]) -> Vec<AttachmentImage> {
    let mut out = Vec::new();
    for raw in paths.iter().take(MAX_IMAGE_ATTACHMENTS) {
        let p = Path::new(raw);
        let Some(mime) = image_mime_for_path(p) else {
            continue;
        };
        let Ok(meta) = std::fs::metadata(p) else {
            continue;
        };
        if !meta.is_file() || meta.len() as usize > MAX_IMAGE_ATTACHMENT_BYTES {
            continue;
        }
        let Ok(bytes) = std::fs::read(p) else {
            continue;
        };
        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        out.push(AttachmentImage {
            mime_type: mime.to_string(),
            base64_data: b64,
            label: p.file_name().and_then(|n| n.to_str()).map(str::to_string),
        });
    }
    out
}

fn image_mime_for_path(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        _ => None,
    }
}

/// Estimates cost in whole cents from token usage and optional per-model pricing overrides.
/// Local `openai_compatible` backends (e.g. Spark) default to `0` cents unless pricing is configured.
pub fn estimate_cost_cents(
    kind: ApiBackendKind,
    model: &str,
    usage: ApiUsage,
    pricing: &BTreeMap<String, ModelPricing>,
) -> i64 {
    let rates = pricing
        .get(model)
        .cloned()
        .or_else(|| {
            pricing
                .iter()
                .find(|(k, _)| model.starts_with(k.as_str()))
                .map(|(_, v)| v.clone())
        })
        .unwrap_or_else(|| default_model_pricing(kind, model));

    let usd = (usage.input_tokens.max(0) as f64 / 1_000_000.0) * rates.input_per_mtok_usd
        + (usage.output_tokens.max(0) as f64 / 1_000_000.0) * rates.output_per_mtok_usd;
    if usd <= 0.0 {
        0
    } else {
        (usd * 100.0).ceil() as i64
    }
}

fn default_model_pricing(kind: ApiBackendKind, model: &str) -> ModelPricing {
    let lower = model.to_ascii_lowercase();
    match kind {
        ApiBackendKind::OpenaiCompatible => ModelPricing::default(),
        ApiBackendKind::AnthropicMessages | ApiBackendKind::ClaudeManaged => {
            if lower.contains("opus") {
                ModelPricing { input_per_mtok_usd: 15.0, output_per_mtok_usd: 75.0 }
            } else if lower.contains("haiku") {
                ModelPricing { input_per_mtok_usd: 0.8, output_per_mtok_usd: 4.0 }
            } else {
                ModelPricing { input_per_mtok_usd: 3.0, output_per_mtok_usd: 15.0 }
            }
        }
        ApiBackendKind::GeminiInteractions | ApiBackendKind::GeminiManaged => {
            if lower.contains("flash") {
                ModelPricing { input_per_mtok_usd: 0.3, output_per_mtok_usd: 2.5 }
            } else {
                ModelPricing { input_per_mtok_usd: 1.25, output_per_mtok_usd: 10.0 }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct FnTransport<F>(F);

    impl<F> ApiHttpTransport for FnTransport<F>
    where
        F: Fn(&str, &[(String, String)], &Value) -> Result<(u16, String), String> + Send + Sync,
    {
        fn post_json<'a>(
            &'a self,
            url: &'a str,
            headers: &'a [(String, String)],
            body: &'a Value,
        ) -> BoxFuture<'a, Result<(u16, String), String>> {
            let res = (self.0)(url, headers, body);
            Box::pin(async move { res })
        }
    }

    fn mock_transport(
        f: impl Fn(&str, &[(String, String)], &Value) -> Result<(u16, String), String>
        + Send
        + Sync
        + 'static,
    ) -> Arc<dyn ApiHttpTransport> {
        Arc::new(FnTransport(f))
    }
    fn header_val<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    #[tokio::test]
    async fn openai_compatible_sends_vision_and_parses_tool_calls() {
        let captured = Arc::new(Mutex::new(Vec::<Value>::new()));
        let cap_clone = Arc::clone(&captured);
        let client = DirectApiClient::from_transport(mock_transport(
            move |url, headers, body| {
                assert_eq!(url, "http://spark.local:8000/v1/chat/completions");
                assert_eq!(header_val(headers, "authorization"), Some("Bearer spark-tok-12345"));
                cap_clone.lock().unwrap().push(body.clone());
                Ok((
                    200,
                    json!({
                        "choices": [{
                            "finish_reason": "tool_calls",
                            "message": {
                                "role": "assistant",
                                "content": null,
                                "tool_calls": [{
                                    "id": "tc_1",
                                    "type": "function",
                                    "function": {
                                        "name": "read_file",
                                        "arguments": "{\"path\":\"src/lib.rs\"}"
                                    }
                                }]
                            }
                        }],
                        "usage": { "prompt_tokens": 120, "completion_tokens": 35 }
                    })
                    .to_string(),
                ))
            },
        ));
        let mut scrubber = SecretScrubber::new();
        scrubber.add_secret("spark-tok-12345");

        let resp = client
            .chat(
                &ApiClientConfig {
                    kind: ApiBackendKind::OpenaiCompatible,
                    base_url: Some("http://spark.local:8000/v1".into()),
                    api_key: Some("spark-tok-12345".into()),
                    timeout_secs: 10,
                },
                &ApiChatRequest {
                    model: "qwen2.5-vl".into(),
                    system_prompt: "You are a reviewer.".into(),
                    messages: vec![ChatMessage::User {
                        text: "Inspect this screenshot".into(),
                        images: vec![AttachmentImage {
                            mime_type: "image/png".into(),
                            base64_data: "iVBORw==".into(),
                            label: Some("bug.png".into()),
                        }],
                    }],
                    tools: vec![ToolSpec {
                        name: "read_file".into(),
                        description: "Read a file".into(),
                        input_schema: json!({"type": "object"}),
                    }],
                    force_tool_name: None,
                    max_tokens: 512,
                },
                &scrubber,
            )
            .await
            .unwrap();

        assert_eq!(resp.tool_calls.len(), 1);
        assert_eq!(resp.tool_calls[0].name, "read_file");
        assert_eq!(resp.tool_calls[0].arguments["path"], json!("src/lib.rs"));
        assert_eq!(resp.usage, ApiUsage { input_tokens: 120, output_tokens: 35 });

        let sent = captured.lock().unwrap();
        assert_eq!(
            sent[0]["messages"][1]["content"][1]["image_url"]["url"],
            json!("data:image/png;base64,iVBORw==")
        );
    }

    #[tokio::test]
    async fn anthropic_sends_cache_control_and_scrubs_http_errors() {
        let client = DirectApiClient::from_transport(mock_transport(
            |url, headers, body| {
                assert_eq!(url, "https://api.anthropic.com/v1/messages");
                assert_eq!(header_val(headers, "x-api-key"), Some("sk-ant-secret-9999"));
                assert_eq!(header_val(headers, "anthropic-version"), Some(ANTHROPIC_API_VERSION));
                assert_eq!(body["system"][0]["cache_control"]["type"], json!("ephemeral"));
                assert_eq!(body["tools"][0]["cache_control"]["type"], json!("ephemeral"));
                Ok((
                    200,
                    json!({
                        "stop_reason": "tool_use",
                        "content": [
                            { "type": "text", "text": "Done checking." },
                            { "type": "tool_use", "id": "tu_1", "name": "emit_outcome", "input": { "port": "lgtm", "payload": { "summary": "OK" } } }
                        ],
                        "usage": { "input_tokens": 500, "cache_read_input_tokens": 200, "output_tokens": 80 }
                    })
                    .to_string(),
                ))
            },
        ));
        let mut scrubber = SecretScrubber::new();
        scrubber.add_secret("sk-ant-secret-9999");

        let resp = client
            .chat(
                &ApiClientConfig {
                    kind: ApiBackendKind::AnthropicMessages,
                    base_url: None,
                    api_key: Some("sk-ant-secret-9999".into()),
                    timeout_secs: 10,
                },
                &ApiChatRequest {
                    model: "claude-sonnet-4-6".into(),
                    system_prompt: "Check PR".into(),
                    messages: vec![ChatMessage::User { text: "Go".into(), images: vec![] }],
                    tools: vec![ToolSpec {
                        name: "emit_outcome".into(),
                        description: "Emit exit port".into(),
                        input_schema: json!({"type": "object"}),
                    }],
                    force_tool_name: None,
                    max_tokens: 1024,
                },
                &scrubber,
            )
            .await
            .unwrap();

        assert_eq!(resp.text, "Done checking.");
        assert_eq!(resp.tool_calls[0].name, "emit_outcome");
        assert_eq!(resp.usage.input_tokens, 700);
        assert!(
            estimate_cost_cents(
                ApiBackendKind::AnthropicMessages,
                "claude-sonnet-4-6",
                resp.usage,
                &BTreeMap::new()
            ) >= 1
        );

        // Verify HTTP error body scrubs secret keys
        let err_client = DirectApiClient::from_transport(mock_transport(|_, _, _| {
            Ok((401, "invalid key sk-ant-secret-9999 rejected".to_string()))
        }));
        let err = err_client
            .chat(
                &ApiClientConfig {
                    kind: ApiBackendKind::AnthropicMessages,
                    base_url: None,
                    api_key: Some("sk-ant-secret-9999".into()),
                    timeout_secs: 10,
                },
                &ApiChatRequest {
                    model: "claude-sonnet-4-6".into(),
                    system_prompt: String::new(),
                    messages: vec![ChatMessage::User { text: "Hi".into(), images: vec![] }],
                    tools: vec![],
                    force_tool_name: None,
                    max_tokens: 64,
                },
                &scrubber,
            )
            .await
            .unwrap_err();
        let err_text = err.to_string();
        assert!(!err_text.contains("sk-ant-secret-9999"));
        assert!(err_text.contains("[REDACTED]"));
    }

    #[tokio::test]
    async fn gemini_uses_header_auth_and_parses_function_calls() {
        let client = DirectApiClient::from_transport(mock_transport(
            |url, headers, body| {
                assert_eq!(
                    url,
                    "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:generateContent"
                );
                assert!(!url.contains("gem-secret-key-8888"));
                assert_eq!(header_val(headers, "x-goog-api-key"), Some("gem-secret-key-8888"));
                assert!(body["tools"][0]["functionDeclarations"].is_array());
                Ok((
                    200,
                    json!({
                        "candidates": [{
                            "finishReason": "STOP",
                            "content": {
                                "role": "model",
                                "parts": [{
                                    "functionCall": {
                                        "name": "emit_outcome",
                                        "args": { "port": "lgtm", "payload": { "summary": "Clean" } }
                                    }
                                }]
                            }
                        }],
                        "usageMetadata": { "promptTokenCount": 300, "candidatesTokenCount": 50 }
                    })
                    .to_string(),
                ))
            },
        ));
        let mut scrubber = SecretScrubber::new();
        scrubber.add_secret("gem-secret-key-8888");

        let resp = client
            .chat(
                &ApiClientConfig {
                    kind: ApiBackendKind::GeminiInteractions,
                    base_url: None,
                    api_key: Some("gem-secret-key-8888".into()),
                    timeout_secs: 10,
                },
                &ApiChatRequest {
                    model: "gemini-2.5-pro".into(),
                    system_prompt: "Review".into(),
                    messages: vec![ChatMessage::User { text: "PR #1".into(), images: vec![] }],
                    tools: vec![ToolSpec {
                        name: "emit_outcome".into(),
                        description: "Emit".into(),
                        input_schema: json!({"type": "object"}),
                    }],
                    force_tool_name: Some("emit_outcome".into()),
                    max_tokens: 1024,
                },
                &scrubber,
            )
            .await
            .unwrap();

        assert_eq!(resp.tool_calls.len(), 1);
        assert_eq!(resp.tool_calls[0].name, "emit_outcome");
        assert_eq!(resp.usage, ApiUsage { input_tokens: 300, output_tokens: 50 });
        assert_eq!(
            estimate_cost_cents(ApiBackendKind::OpenaiCompatible, "qwen", resp.usage, &BTreeMap::new()),
            0
        );
    }
}
