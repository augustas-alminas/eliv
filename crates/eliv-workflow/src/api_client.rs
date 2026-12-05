//! Shared Direct API HTTP transport, normalized chat IR, multimodal attachment loader,
//! and cost accounting.
//!
//! Protocol-specific wire serialization, auth headers, capabilities, default pricing, and
//! extension fields are delegated through [`ApiProviderRegistry`] (`api_providers/*`).
//! Strictly uses paid/local direct API keys (`{{secret.NAME}}` / `env:VAR`), never replays
//! consumer OAuth tokens, and scrubs all resolved keys from error messages.

use crate::api_providers::{
    ApiProviderRegistry, HttpMethod, ManagedOutputResult, ManagedPollResult, ManagedSessionHandle,
    ManagedStartRequest, PreparedHttpRequest,
};
use crate::engine::BoxFuture;
use base64::Engine;
use eliv_core::workflows::{ApiBackendKind, ModelPricing, SecretScrubber};
use serde::{Deserialize, Serialize};
use serde_json::Value;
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
    pub provider_config: BTreeMap<String, Value>,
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
    let mut builder =
        reqwest::Client::builder().user_agent(concat!("eliv/", env!("CARGO_PKG_VERSION")));
    if timeout_secs > 0 {
        builder = builder.timeout(Duration::from_secs(timeout_secs));
    }
    builder
        .build()
        .map_err(|e| ApiClientError::Transport(e.to_string()))
}

/// Pluggable JSON HTTP transport (real `reqwest::Client` in production, deterministic mock in tests).
pub trait ApiHttpTransport: Send + Sync {
    fn post_json<'a>(
        &'a self,
        url: &'a str,
        headers: &'a [(String, String)],
        body: &'a Value,
    ) -> BoxFuture<'a, Result<(u16, String), String>>;

    fn send_json<'a>(
        &'a self,
        method: HttpMethod,
        url: &'a str,
        headers: &'a [(String, String)],
        body: Option<&'a Value>,
    ) -> BoxFuture<'a, Result<(u16, String), String>> {
        match method {
            HttpMethod::Post => {
                if let Some(payload) = body {
                    self.post_json(url, headers, payload)
                } else {
                    Box::pin(async move {
                        let empty = Value::Object(serde_json::Map::new());
                        self.post_json(url, headers, &empty).await
                    })
                }
            }
            HttpMethod::Get | HttpMethod::Delete => {
                let verb = match method {
                    HttpMethod::Get => "GET",
                    HttpMethod::Delete => "DELETE",
                    HttpMethod::Post => "POST",
                };
                Box::pin(async move {
                    Err(format!(
                        "mock HTTP transport does not implement {verb} for {url}"
                    ))
                })
            }
        }
    }
}

impl ApiHttpTransport for reqwest::Client {
    fn post_json<'a>(
        &'a self,
        url: &'a str,
        headers: &'a [(String, String)],
        body: &'a Value,
    ) -> BoxFuture<'a, Result<(u16, String), String>> {
        self.send_json(HttpMethod::Post, url, headers, Some(body))
    }

    fn send_json<'a>(
        &'a self,
        method: HttpMethod,
        url: &'a str,
        headers: &'a [(String, String)],
        body: Option<&'a Value>,
    ) -> BoxFuture<'a, Result<(u16, String), String>> {
        Box::pin(async move {
            let mut builder = match method {
                HttpMethod::Get => self.get(url),
                HttpMethod::Post => self.post(url),
                HttpMethod::Delete => self.delete(url),
            };
            for (k, v) in headers {
                builder = builder.header(k.as_str(), v.as_str());
            }
            if let Some(payload) = body {
                builder = builder.json(payload);
            }
            let resp = builder.send().await.map_err(|e| e.to_string())?;
            let status = resp.status().as_u16();
            let text = resp.text().await.map_err(|e| e.to_string())?;
            Ok((status, text))
        })
    }
}

#[derive(Clone)]
pub struct DirectApiClient {
    transport: Arc<dyn ApiHttpTransport>,
    providers: ApiProviderRegistry,
}

impl DirectApiClient {
    pub fn new(timeout_secs: u64) -> Result<Self, ApiClientError> {
        Ok(Self {
            transport: Arc::new(build_http_client(timeout_secs)?),
            providers: ApiProviderRegistry::with_builtins(),
        })
    }

    pub fn from_client(http: reqwest::Client) -> Self {
        Self {
            transport: Arc::new(http),
            providers: ApiProviderRegistry::with_builtins(),
        }
    }

    pub fn from_transport(transport: Arc<dyn ApiHttpTransport>) -> Self {
        Self {
            transport,
            providers: ApiProviderRegistry::with_builtins(),
        }
    }

    pub fn with_providers(mut self, providers: ApiProviderRegistry) -> Self {
        self.providers = providers;
        self
    }

    pub fn providers(&self) -> &ApiProviderRegistry {
        &self.providers
    }

    pub async fn chat(
        &self,
        cfg: &ApiClientConfig,
        req: &ApiChatRequest,
        scrubber: &SecretScrubber,
    ) -> Result<ApiChatResponse, ApiClientError> {
        let provider = self.provider_for(cfg.kind)?;
        let prepared = provider.prepare_chat_request(cfg, req)?;
        let raw_json = send_prepared_request(&*self.transport, &prepared, scrubber).await?;
        provider.parse_chat_response(&raw_json)
    }

    pub async fn managed_start(
        &self,
        cfg: &ApiClientConfig,
        req: &ManagedStartRequest,
        scrubber: &SecretScrubber,
    ) -> Result<ManagedSessionHandle, ApiClientError> {
        let provider = self.provider_for(cfg.kind)?;
        let prepared = provider.prepare_managed_start(cfg, req)?;
        let raw_json = send_prepared_request(&*self.transport, &prepared, scrubber).await?;
        provider.parse_managed_start(&raw_json)
    }

    pub async fn managed_poll(
        &self,
        cfg: &ApiClientConfig,
        remote_id: &str,
        scrubber: &SecretScrubber,
    ) -> Result<ManagedPollResult, ApiClientError> {
        let provider = self.provider_for(cfg.kind)?;
        let prepared = provider.prepare_managed_poll(cfg, remote_id)?;
        let raw_json = send_prepared_request(&*self.transport, &prepared, scrubber).await?;
        provider.parse_managed_poll(remote_id, &raw_json)
    }

    pub async fn managed_fetch_output(
        &self,
        cfg: &ApiClientConfig,
        remote_id: &str,
        scrubber: &SecretScrubber,
    ) -> Result<Option<ManagedOutputResult>, ApiClientError> {
        let provider = self.provider_for(cfg.kind)?;
        let Some(prepared) = provider.prepare_managed_output(cfg, remote_id)? else {
            return Ok(None);
        };
        let raw_json = send_prepared_request(&*self.transport, &prepared, scrubber).await?;
        provider.parse_managed_output(&raw_json).map(Some)
    }

    pub async fn managed_cancel(
        &self,
        cfg: &ApiClientConfig,
        remote_id: &str,
        scrubber: &SecretScrubber,
    ) -> Result<bool, ApiClientError> {
        let provider = self.provider_for(cfg.kind)?;
        let Some(prepared) = provider.prepare_managed_cancel(cfg, remote_id)? else {
            return Ok(false);
        };
        let _ = send_prepared_request(&*self.transport, &prepared, scrubber).await?;
        Ok(true)
    }

    fn provider_for(
        &self,
        kind: ApiBackendKind,
    ) -> Result<Arc<dyn crate::api_providers::ApiBackendProvider>, ApiClientError> {
        self.providers.get(kind).ok_or_else(|| {
            ApiClientError::InvalidConfig(format!(
                "No API provider registered for backend kind '{}'",
                kind.as_str()
            ))
        })
    }
}

async fn send_prepared_request(
    transport: &dyn ApiHttpTransport,
    prepared: &PreparedHttpRequest,
    scrubber: &SecretScrubber,
) -> Result<Value, ApiClientError> {
    let (status, raw_text) = transport
        .send_json(
            prepared.method,
            &prepared.url,
            &prepared.headers,
            prepared.body.as_ref(),
        )
        .await
        .map_err(|e| ApiClientError::Transport(scrubber.scrub_str(&e)))?;
    if !(200..300).contains(&status) {
        let truncated: String = raw_text.chars().take(1200).collect();
        return Err(ApiClientError::HttpStatus {
            status,
            body: scrubber.scrub_str(&truncated),
        });
    }
    if raw_text.trim().is_empty() {
        return Ok(Value::Object(serde_json::Map::new()));
    }
    serde_json::from_str(&raw_text)
        .map_err(|e| ApiClientError::InvalidResponse(scrubber.scrub_str(&e.to_string())))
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

/// Estimates cost in whole cents from token usage, optional per-model pricing overrides,
/// and the provider's default pricing schedule.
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
        .unwrap_or_else(|| {
            ApiProviderRegistry::with_builtins()
                .get(kind)
                .map(|p| p.default_pricing(model))
                .unwrap_or_default()
        });

    let usd = (usage.input_tokens.max(0) as f64 / 1_000_000.0) * rates.input_per_mtok_usd
        + (usage.output_tokens.max(0) as f64 / 1_000_000.0) * rates.output_per_mtok_usd;
    if usd <= 0.0 {
        0
    } else {
        (usd * 100.0).ceil() as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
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
    async fn openai_compatible_sends_vision_reasoning_and_parses_tool_calls() {
        let captured = Arc::new(Mutex::new(Vec::<Value>::new()));
        let cap_clone = Arc::clone(&captured);
        let client = DirectApiClient::from_transport(mock_transport(
            move |url, headers, body| {
                assert_eq!(url, "http://127.0.0.1:8000/v1/chat/completions");
                assert_eq!(
                    header_val(headers, "authorization"),
                    Some("Bearer local-tok-12345")
                );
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
        scrubber.add_secret("local-tok-12345");
        let mut provider_config = BTreeMap::new();
        provider_config.insert("reasoning_effort".into(), json!("high"));

        let resp = client
            .chat(
                &ApiClientConfig {
                    kind: ApiBackendKind::OpenaiCompatible,
                    base_url: Some("http://127.0.0.1:8000/v1".into()),
                    api_key: Some("local-tok-12345".into()),
                    timeout_secs: 10,
                    provider_config,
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
        assert_eq!(
            resp.usage,
            ApiUsage {
                input_tokens: 120,
                output_tokens: 35
            }
        );

        let sent = captured.lock().unwrap();
        assert_eq!(
            sent[0]["messages"][1]["content"][1]["image_url"]["url"],
            json!("data:image/png;base64,iVBORw==")
        );
        assert_eq!(sent[0]["reasoning_effort"], json!("high"));
    }

    #[tokio::test]
    async fn anthropic_sends_cache_control_beta_and_scrubs_http_errors() {
        let client = DirectApiClient::from_transport(mock_transport(
            |url, headers, body| {
                assert_eq!(url, "https://api.anthropic.com/v1/messages");
                assert_eq!(
                    header_val(headers, "x-api-key"),
                    Some("sk-ant-secret-9999")
                );
                assert_eq!(
                    header_val(headers, "anthropic-version"),
                    Some(ANTHROPIC_API_VERSION)
                );
                assert_eq!(
                    header_val(headers, "anthropic-beta"),
                    Some("extended-cache-ttl-2025-04-11")
                );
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
        let mut provider_config = BTreeMap::new();
        provider_config.insert(
            "anthropic_beta".into(),
            json!("extended-cache-ttl-2025-04-11"),
        );

        let resp = client
            .chat(
                &ApiClientConfig {
                    kind: ApiBackendKind::AnthropicMessages,
                    base_url: None,
                    api_key: Some("sk-ant-secret-9999".into()),
                    timeout_secs: 10,
                    provider_config,
                },
                &ApiChatRequest {
                    model: "claude-sonnet-4-6".into(),
                    system_prompt: "Check PR".into(),
                    messages: vec![ChatMessage::User {
                        text: "Go".into(),
                        images: vec![],
                    }],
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

        // Verify prompt caching can be disabled via provider_config
        let no_cache_client = DirectApiClient::from_transport(mock_transport(|_, _, body| {
            assert!(body["system"][0].get("cache_control").is_none());
            Ok((
                200,
                json!({
                    "stop_reason": "end_turn",
                    "content": [{ "type": "text", "text": "No cache" }],
                    "usage": { "input_tokens": 10, "output_tokens": 5 }
                })
                .to_string(),
            ))
        }));
        let mut disable_cache = BTreeMap::new();
        disable_cache.insert("enable_prompt_caching".into(), json!(false));
        let no_cache_resp = no_cache_client
            .chat(
                &ApiClientConfig {
                    kind: ApiBackendKind::AnthropicMessages,
                    base_url: None,
                    api_key: Some("sk-ant-secret-9999".into()),
                    timeout_secs: 10,
                    provider_config: disable_cache,
                },
                &ApiChatRequest {
                    model: "claude-sonnet-4-6".into(),
                    system_prompt: "Check PR".into(),
                    messages: vec![ChatMessage::User {
                        text: "Go".into(),
                        images: vec![],
                    }],
                    tools: vec![],
                    force_tool_name: None,
                    max_tokens: 64,
                },
                &scrubber,
            )
            .await
            .unwrap();
        assert_eq!(no_cache_resp.text, "No cache");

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
                    provider_config: BTreeMap::new(),
                },
                &ApiChatRequest {
                    model: "claude-sonnet-4-6".into(),
                    system_prompt: String::new(),
                    messages: vec![ChatMessage::User {
                        text: "Hi".into(),
                        images: vec![],
                    }],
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
    async fn gemini_uses_header_auth_thinking_budget_and_parses_function_calls() {
        let client = DirectApiClient::from_transport(mock_transport(
            |url, headers, body| {
                assert_eq!(
                    url,
                    "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:generateContent"
                );
                assert!(!url.contains("gem-secret-key-8888"));
                assert_eq!(
                    header_val(headers, "x-goog-api-key"),
                    Some("gem-secret-key-8888")
                );
                assert!(body["tools"][0]["functionDeclarations"].is_array());
                assert_eq!(
                    body["generationConfig"]["thinkingConfig"]["thinkingBudget"],
                    json!(2048)
                );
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
        let mut provider_config = BTreeMap::new();
        provider_config.insert("thinking_budget".into(), json!(2048));

        let resp = client
            .chat(
                &ApiClientConfig {
                    kind: ApiBackendKind::GeminiInteractions,
                    base_url: None,
                    api_key: Some("gem-secret-key-8888".into()),
                    timeout_secs: 10,
                    provider_config,
                },
                &ApiChatRequest {
                    model: "gemini-2.5-pro".into(),
                    system_prompt: "Review".into(),
                    messages: vec![ChatMessage::User {
                        text: "PR #1".into(),
                        images: vec![],
                    }],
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
        assert_eq!(
            resp.usage,
            ApiUsage {
                input_tokens: 300,
                output_tokens: 50
            }
        );
        assert_eq!(
            estimate_cost_cents(
                ApiBackendKind::OpenaiCompatible,
                "qwen",
                resp.usage,
                &BTreeMap::new()
            ),
            0
        );
    }

    #[test]
    fn provider_registry_exposes_descriptors_and_capabilities() {
        let reg = ApiProviderRegistry::with_builtins();
        let descs = reg.descriptors();
        assert_eq!(descs.len(), 5);
        let oai = descs.iter().find(|d| d.id == "openai_compatible").unwrap();
        assert!(oai.requires_base_url);
        assert!(!oai.requires_api_key);
        let ant = descs.iter().find(|d| d.id == "anthropic_messages").unwrap();
        assert!(ant.capabilities.prompt_caching);
        assert!(ant.extra_fields.iter().any(|f| f.id == "enable_prompt_caching"));
        let cm = descs.iter().find(|d| d.id == "claude_managed").unwrap();
        assert!(cm.capabilities.managed_async);
    }
}
