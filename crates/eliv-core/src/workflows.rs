//! Durable workflow entities, secret reference parsing/scrubbing, and SQLite CRUD
//! over Migration V4 tables (`api_backends`, `workflow_templates`, `workflow_tools`,
//! `project_workflows`, `trigger_cursors`, `workflow_runs`, `workflow_run_steps`,
//! `workflow_approvals`).

use crate::db::Db;
use crate::error::{CoreError, Result};
use crate::types::{double_option, now_ms};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_SECRET_NAME_LEN: usize = 64;
pub const MAX_WORKFLOW_GRAPH_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_STEP_PAYLOAD_BYTES: usize = 1024 * 1024;
pub const REDACTED_MARKER: &str = "[REDACTED]";
const MIN_SCRUB_SECRET_LEN: usize = 4;
const KV_KEY_SECRET_METADATA: &str = "workflow_secret_names";
const KV_KEY_WORKFLOW_PRESETS: &str = "workflow_node_presets";
const MAX_WORKFLOW_PRESETS: usize = 200;

/// Non-secret metadata for a named credential stored in the OS credential store.
/// Secret values are never persisted in SQLite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretMetadata {
    pub name: String,
    pub updated_at: i64,
}

/// Reusable Studio node/snippet preset saved in `kv_state` (validated free of raw secrets).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowPresetRecord {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub nodes: Vec<Value>,
    #[serde(default)]
    pub edges: Vec<Value>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewWorkflowPreset {
    pub id: String,
    pub name: String,
    pub description: String,
    pub nodes: Vec<Value>,
    pub edges: Vec<Value>,
}

// ---------------------------------------------------------------------------
// Secret references & log scrubbing
// ---------------------------------------------------------------------------

/// Validates a named secret identifier (`^[A-Za-z][A-Za-z0-9_.-]{0,63}$`).
pub fn validate_secret_name(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > MAX_SECRET_NAME_LEN {
        return Err(CoreError::InvalidInput(format!(
            "Secret name must be between 1 and {MAX_SECRET_NAME_LEN} characters"
        )));
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err(CoreError::InvalidInput("Secret name must not be empty".to_string()));
    };
    if !first.is_ascii_alphabetic() {
        return Err(CoreError::InvalidInput(
            "Secret name must start with an ASCII letter".to_string(),
        ));
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')) {
        return Err(CoreError::InvalidInput(
            "Secret name may contain only ASCII letters, digits, '_', '.', and '-'".to_string(),
        ));
    }
    Ok(())
}

/// Validates an environment variable identifier (`^[A-Za-z_][A-Za-z0-9_]{0,127}$`).
pub fn validate_env_var_name(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > 128 {
        return Err(CoreError::InvalidInput(
            "Environment variable name must be between 1 and 128 characters".to_string(),
        ));
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err(CoreError::InvalidInput(
            "Environment variable name must not be empty".to_string(),
        ));
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return Err(CoreError::InvalidInput(
            "Environment variable name must start with an ASCII letter or '_'".to_string(),
        ));
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(CoreError::InvalidInput(
            "Environment variable name may contain only ASCII letters, digits, and '_'".to_string(),
        ));
    }
    Ok(())
}

/// A non-secret reference to a credential stored in the OS credential store or an environment variable.
/// Raw keys are rejected on parse so credentials are never persisted in SQLite or exported graphs.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SecretRef {
    /// `{{secret.NAME}}` stored in the OS credential manager.
    Keyring(String),
    /// `env:VAR_NAME` resolved from the daemon environment.
    Env(String),
}

impl SecretRef {
    pub fn parse(raw: &str) -> Result<Self> {
        let trimmed = raw.trim();
        if let Some(rest) = trimmed
            .strip_prefix("{{secret.")
            .and_then(|s| s.strip_suffix("}}"))
        {
            validate_secret_name(rest)?;
            return Ok(Self::Keyring(rest.to_string()));
        }
        if let Some(var) = trimmed.strip_prefix("env:") {
            validate_env_var_name(var)?;
            return Ok(Self::Env(var.to_string()));
        }
        Err(CoreError::InvalidInput(
            "Secret reference must be '{{secret.NAME}}' or 'env:VAR_NAME'; raw keys are not permitted"
                .to_string(),
        ))
    }

    pub fn as_ref_string(&self) -> String {
        match self {
            Self::Keyring(name) => format!("{{{{secret.{name}}}}}"),
            Self::Env(var) => format!("env:{var}"),
        }
    }
}

/// Extracts all unique valid `{{secret.NAME}}` names referenced within `text`.
pub fn extract_secret_placeholders(text: &str) -> Vec<String> {
    let mut found = BTreeSet::new();
    let mut rest = text;
    while let Some(start) = rest.find("{{secret.") {
        let after = &rest[start + "{{secret.".len()..];
        let Some(end) = after.find("}}") else {
            break;
        };
        let candidate = &after[..end];
        if validate_secret_name(candidate).is_ok() {
            found.insert(candidate.to_string());
        }
        rest = &after[end + 2..];
    }
    found.into_iter().collect()
}

/// Detects common raw API key/token prefixes that must never be stored directly in configs or exports.
pub fn looks_like_raw_secret(value: &str) -> Option<&'static str> {
    const PREFIXES: &[(&str, &str)] = &[
        ("sk-ant-", "Anthropic API key"),
        ("sk-proj-", "OpenAI project API key"),
        ("sk-", "API key"),
        ("AIza", "Google API key"),
        ("ghp_", "GitHub personal access token"),
        ("github_pat_", "GitHub fine-grained token"),
        ("xoxb-", "Slack bot token"),
        ("xoxp-", "Slack user token"),
        ("glpat-", "GitLab personal access token"),
    ];
    for (prefix, label) in PREFIXES {
        if let Some(idx) = value.find(prefix) {
            let tail = &value[idx + prefix.len()..];
            let token_chars = tail
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
                .count();
            if token_chars >= 12 {
                return Some(label);
            }
        }
    }
    None
}

/// Redacts resolved secret values from logs, error messages, step traces, and JSON outputs.
#[derive(Debug, Default, Clone)]
pub struct SecretScrubber {
    secrets: Vec<String>,
}

impl SecretScrubber {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_secret(&mut self, value: impl Into<String>) {
        let s = value.into();
        if s.len() < MIN_SCRUB_SECRET_LEN {
            return;
        }
        if !self.secrets.iter().any(|existing| existing == &s) {
            self.secrets.push(s);
            // Scrub longest secrets first so overlapping substrings cannot leak a remainder.
            self.secrets.sort_by_key(|b| std::cmp::Reverse(b.len()));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.secrets.is_empty()
    }

    pub fn scrub_str(&self, input: &str) -> String {
        if self.secrets.is_empty() || input.is_empty() {
            return input.to_string();
        }
        let mut out = input.to_string();
        for secret in &self.secrets {
            if out.contains(secret.as_str()) {
                out = out.replace(secret.as_str(), REDACTED_MARKER);
            }
        }
        out
    }

    pub fn scrub_json(&self, value: &Value) -> Value {
        if self.secrets.is_empty() {
            return value.clone();
        }
        match value {
            Value::String(s) => Value::String(self.scrub_str(s)),
            Value::Array(items) => Value::Array(items.iter().map(|v| self.scrub_json(v)).collect()),
            Value::Object(map) => {
                let mut next = serde_json::Map::with_capacity(map.len());
                for (k, v) in map {
                    next.insert(k.clone(), self.scrub_json(v));
                }
                Value::Object(next)
            }
            _ => value.clone(),
        }
    }
}

// ---------------------------------------------------------------------------
// API backends
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiBackendKind {
    OpenaiCompatible,
    AnthropicMessages,
    GeminiInteractions,
    ClaudeManaged,
    GeminiManaged,
}

impl ApiBackendKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenaiCompatible => "openai_compatible",
            Self::AnthropicMessages => "anthropic_messages",
            Self::GeminiInteractions => "gemini_interactions",
            Self::ClaudeManaged => "claude_managed",
            Self::GeminiManaged => "gemini_managed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "openai_compatible" => Some(Self::OpenaiCompatible),
            "anthropic_messages" => Some(Self::AnthropicMessages),
            "gemini_interactions" => Some(Self::GeminiInteractions),
            "claude_managed" => Some(Self::ClaudeManaged),
            "gemini_managed" => Some(Self::GeminiManaged),
            _ => None,
        }
    }
}

/// Optional per-model pricing overrides in USD per million tokens.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelPricing {
    #[serde(default)]
    pub input_per_mtok_usd: f64,
    #[serde(default)]
    pub output_per_mtok_usd: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApiBackendRecord {
    pub id: String,
    pub name: String,
    pub kind: ApiBackendKind,
    pub base_url: Option<String>,
    pub secret_ref: Option<String>,
    pub default_model: Option<String>,
    pub models: Vec<String>,
    /// Maximum concurrent in-flight requests (`0` = unlimited).
    pub max_concurrent: i64,
    /// Optional daily spend cap in cents (`None` or `Some(0)` = unlimited).
    pub daily_spend_cap_cents: Option<i64>,
    pub pricing: BTreeMap<String, ModelPricing>,
    #[serde(default)]
    pub provider_config: BTreeMap<String, Value>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewApiBackend {
    pub id: String,
    pub name: String,
    pub kind: ApiBackendKind,
    pub base_url: Option<String>,
    pub secret_ref: Option<String>,
    pub default_model: Option<String>,
    pub models: Vec<String>,
    pub max_concurrent: i64,
    pub daily_spend_cap_cents: Option<i64>,
    pub pricing: BTreeMap<String, ModelPricing>,
    pub provider_config: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ApiBackendPatch {
    pub name: Option<String>,
    pub kind: Option<ApiBackendKind>,
    #[serde(default, deserialize_with = "double_option")]
    pub base_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub secret_ref: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub default_model: Option<Option<String>>,
    pub models: Option<Vec<String>>,
    pub max_concurrent: Option<i64>,
    #[serde(default, deserialize_with = "double_option")]
    pub daily_spend_cap_cents: Option<Option<i64>>,
    pub pricing: Option<BTreeMap<String, ModelPricing>>,
    pub provider_config: Option<BTreeMap<String, Value>>,
}

fn validate_backend_fields(
    name: &str,
    kind: ApiBackendKind,
    base_url: Option<&str>,
    secret_ref: Option<&str>,
    max_concurrent: i64,
    daily_spend_cap_cents: Option<i64>,
) -> Result<(String, Option<String>, Option<String>)> {
    let clean_name = name.trim();
    if clean_name.is_empty() || clean_name.len() > 80 {
        return Err(CoreError::InvalidInput(
            "Backend name must be between 1 and 80 characters".to_string(),
        ));
    }
    if max_concurrent < 0 {
        return Err(CoreError::InvalidInput(
            "max_concurrent must be 0 (unlimited) or a positive integer".to_string(),
        ));
    }
    if let Some(cap) = daily_spend_cap_cents
        && cap < 0
    {
        return Err(CoreError::InvalidInput(
            "daily_spend_cap_cents must be 0 (unlimited) or a positive integer".to_string(),
        ));
    }
    let clean_url = base_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_end_matches('/').to_string());
    if kind == ApiBackendKind::OpenaiCompatible && clean_url.is_none() {
        return Err(CoreError::InvalidInput(
            "openai_compatible backends require base_url".to_string(),
        ));
    }
    if let Some(ref url) = clean_url
        && !(url.starts_with("http://") || url.starts_with("https://"))
    {
        return Err(CoreError::InvalidInput(
            "base_url must start with http:// or https://".to_string(),
        ));
    }
    let clean_secret = match secret_ref.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => Some(SecretRef::parse(raw)?.as_ref_string()),
        None => None,
    };
    Ok((clean_name.to_string(), clean_url, clean_secret))
}

fn encode_provider_config(provider_config: &BTreeMap<String, Value>) -> Result<String> {
    let encoded = serde_json::to_string(provider_config)?;
    if encoded.len() > 64 * 1024 {
        return Err(CoreError::InvalidInput(
            "provider_config exceeds maximum size of 64 KiB".to_string(),
        ));
    }
    if let Some(secret_kind) = looks_like_raw_secret(&encoded) {
        return Err(CoreError::InvalidInput(format!(
            "provider_config appears to contain a raw {secret_kind}; store credentials in Secrets instead"
        )));
    }
    Ok(encoded)
}

// ---------------------------------------------------------------------------
// Templates, custom tools, bindings, cursors
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowTemplateRecord {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub graph_json: String,
    pub schema_version: i64,
    pub builtin: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewWorkflowTemplate {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub graph_json: String,
    pub schema_version: i64,
    pub builtin: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct WorkflowTemplatePatch {
    pub slug: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub graph_json: Option<String>,
    pub schema_version: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowToolKind {
    Command,
    Http,
}

impl WorkflowToolKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Command => "command",
            Self::Http => "http",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "command" => Some(Self::Command),
            "http" => Some(Self::Http),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowToolRecord {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: WorkflowToolKind,
    pub read_only: bool,
    pub config: Value,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewWorkflowTool {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: WorkflowToolKind,
    pub read_only: bool,
    pub config: Value,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct WorkflowToolPatch {
    pub name: Option<String>,
    pub description: Option<String>,
    pub kind: Option<WorkflowToolKind>,
    pub read_only: Option<bool>,
    pub config: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectWorkflowRecord {
    pub id: String,
    pub project_id: Option<String>,
    pub template_id: String,
    pub name: String,
    pub enabled: bool,
    pub pinned_action: bool,
    pub agent_callable: bool,
    pub params: Value,
    pub autonomy: Value,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewProjectWorkflow {
    pub id: String,
    pub project_id: Option<String>,
    pub template_id: String,
    pub name: String,
    pub enabled: bool,
    pub pinned_action: bool,
    pub agent_callable: bool,
    pub params: Value,
    pub autonomy: Value,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ProjectWorkflowPatch {
    #[serde(default, deserialize_with = "double_option")]
    pub project_id: Option<Option<String>>,
    pub template_id: Option<String>,
    pub name: Option<String>,
    pub enabled: Option<bool>,
    pub pinned_action: Option<bool>,
    pub agent_callable: Option<bool>,
    pub params: Option<Value>,
    pub autonomy: Option<Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerCursorState {
    Fired,
    SkippedBurst,
    Ignored,
}

impl TriggerCursorState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fired => "fired",
            Self::SkippedBurst => "skipped_burst",
            Self::Ignored => "ignored",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "fired" => Some(Self::Fired),
            "skipped_burst" => Some(Self::SkippedBurst),
            "ignored" => Some(Self::Ignored),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TriggerCursorRecord {
    pub binding_id: String,
    pub dedup_key: String,
    pub state: TriggerCursorState,
    pub payload: Option<Value>,
    pub seen_at: i64,
}

#[derive(Debug, Clone)]
pub struct UpsertTriggerCursor {
    pub binding_id: String,
    pub dedup_key: String,
    pub state: TriggerCursorState,
    pub payload: Option<Value>,
}

// ---------------------------------------------------------------------------
// Runs, steps, approvals
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowTriggerKind {
    Action,
    Schedule,
    Webhook,
    GithubPr,
    PollCommand,
    DryRun,
}

impl WorkflowTriggerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Action => "action",
            Self::Schedule => "schedule",
            Self::Webhook => "webhook",
            Self::GithubPr => "github_pr",
            Self::PollCommand => "poll_command",
            Self::DryRun => "dry_run",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "action" => Some(Self::Action),
            "schedule" => Some(Self::Schedule),
            "webhook" => Some(Self::Webhook),
            "github_pr" => Some(Self::GithubPr),
            "poll_command" => Some(Self::PollCommand),
            "dry_run" => Some(Self::DryRun),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowRunStatus {
    Queued,
    Running,
    WaitingApproval,
    Succeeded,
    Failed,
    Cancelled,
}

impl WorkflowRunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::WaitingApproval => "waiting_approval",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "queued" => Some(Self::Queued),
            "running" => Some(Self::Running),
            "waiting_approval" => Some(Self::WaitingApproval),
            "succeeded" => Some(Self::Succeeded),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowRunRecord {
    pub id: String,
    pub binding_id: Option<String>,
    pub template_id: String,
    pub project_id: Option<String>,
    pub trigger_kind: WorkflowTriggerKind,
    pub trigger_summary: String,
    pub trigger_payload: Value,
    pub attachments: Vec<String>,
    pub handoff_session_id: Option<String>,
    pub dry_run: bool,
    pub status: WorkflowRunStatus,
    pub error_message: Option<String>,
    pub graph_snapshot: String,
    pub total_input_tokens: i64,
    pub total_output_tokens: i64,
    pub est_cost_cents: i64,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct NewWorkflowRun {
    pub id: String,
    pub binding_id: Option<String>,
    pub template_id: String,
    pub project_id: Option<String>,
    pub trigger_kind: WorkflowTriggerKind,
    pub trigger_summary: String,
    pub trigger_payload: Value,
    pub attachments: Vec<String>,
    pub dry_run: bool,
    pub status: WorkflowRunStatus,
    pub graph_snapshot: String,
}

#[derive(Debug, Clone, Default)]
pub struct WorkflowRunListQuery {
    pub project_id: Option<String>,
    pub binding_id: Option<String>,
    pub status: Option<WorkflowRunStatus>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowStepStatus {
    Pending,
    Running,
    WaitingApproval,
    Succeeded,
    Failed,
    Skipped,
    Cancelled,
}

impl WorkflowStepStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::WaitingApproval => "waiting_approval",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "running" => Some(Self::Running),
            "waiting_approval" => Some(Self::WaitingApproval),
            "succeeded" => Some(Self::Succeeded),
            "failed" => Some(Self::Failed),
            "skipped" => Some(Self::Skipped),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowRunStepRecord {
    pub id: i64,
    pub run_id: String,
    pub node_id: String,
    pub node_kind: String,
    pub attempt: i64,
    pub status: WorkflowStepStatus,
    pub selected_ports: Vec<String>,
    pub input: Option<Value>,
    pub output: Option<Value>,
    pub trace: Option<Value>,
    pub session_id: Option<String>,
    pub turns_used: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub est_cost_cents: i64,
    pub error_message: Option<String>,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct NewWorkflowRunStep {
    pub run_id: String,
    pub node_id: String,
    pub node_kind: String,
    pub attempt: i64,
    pub status: WorkflowStepStatus,
    pub input: Option<Value>,
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct FinishWorkflowRunStep {
    pub status: Option<WorkflowStepStatus>,
    pub selected_ports: Vec<String>,
    pub output: Option<Value>,
    pub trace: Option<Value>,
    pub session_id: Option<String>,
    pub turns_used: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub est_cost_cents: i64,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowApprovalStatus {
    Pending,
    Approved,
    Rejected,
    Expired,
}

impl WorkflowApprovalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
            Self::Expired => "expired",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "approved" => Some(Self::Approved),
            "rejected" => Some(Self::Rejected),
            "expired" => Some(Self::Expired),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowApprovalRecord {
    pub id: String,
    pub run_id: String,
    pub step_id: i64,
    pub node_id: String,
    pub title: String,
    pub action_kind: String,
    pub preview: Value,
    pub status: WorkflowApprovalStatus,
    pub edited_payload: Option<Value>,
    pub created_at: i64,
    pub decided_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct NewWorkflowApproval {
    pub id: String,
    pub run_id: String,
    pub step_id: i64,
    pub node_id: String,
    pub title: String,
    pub action_kind: String,
    pub preview: Value,
}

#[derive(Debug, Clone)]
pub struct DecideWorkflowApproval {
    pub status: WorkflowApprovalStatus,
    pub edited_payload: Option<Value>,
}

// ---------------------------------------------------------------------------
// Row mappers
// ---------------------------------------------------------------------------

const API_BACKEND_COLUMNS: &str = "id, name, kind, base_url, secret_ref, default_model, models_json, max_concurrent, daily_spend_cap_cents, pricing_json, provider_config_json, created_at, updated_at";
const TEMPLATE_COLUMNS: &str = "id, slug, name, description, graph_json, schema_version, builtin, created_at, updated_at";
const TOOL_COLUMNS: &str = "id, name, description, kind, read_only, config_json, created_at, updated_at";
const BINDING_COLUMNS: &str = "id, project_id, template_id, name, enabled, pinned_action, agent_callable, params_json, autonomy_json, created_at, updated_at";
const RUN_COLUMNS: &str = "id, binding_id, template_id, project_id, trigger_kind, trigger_summary, trigger_payload, attachments_json, handoff_session_id, dry_run, status, error_message, graph_snapshot, total_input_tokens, total_output_tokens, est_cost_cents, started_at, finished_at";
const STEP_COLUMNS: &str = "id, run_id, node_id, node_kind, attempt, status, selected_ports, input_json, output_json, trace_json, session_id, turns_used, input_tokens, output_tokens, est_cost_cents, error_message, started_at, finished_at";
const APPROVAL_COLUMNS: &str = "id, run_id, step_id, node_id, title, action_kind, preview_json, status, edited_payload, created_at, decided_at";

fn map_api_backend(row: &Row<'_>) -> rusqlite::Result<ApiBackendRecord> {
    let kind_str: String = row.get(2)?;
    let models_raw: String = row.get(6)?;
    let pricing_raw: String = row.get(9)?;
    let provider_cfg_raw: String = row.get(10)?;
    Ok(ApiBackendRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        kind: ApiBackendKind::parse(&kind_str).unwrap_or(ApiBackendKind::OpenaiCompatible),
        base_url: row.get(3)?,
        secret_ref: row.get(4)?,
        default_model: row.get(5)?,
        models: serde_json::from_str(&models_raw).unwrap_or_default(),
        max_concurrent: row.get(7)?,
        daily_spend_cap_cents: row.get(8)?,
        pricing: serde_json::from_str(&pricing_raw).unwrap_or_default(),
        provider_config: serde_json::from_str(&provider_cfg_raw).unwrap_or_default(),
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

fn map_template(row: &Row<'_>) -> rusqlite::Result<WorkflowTemplateRecord> {
    Ok(WorkflowTemplateRecord {
        id: row.get(0)?,
        slug: row.get(1)?,
        name: row.get(2)?,
        description: row.get(3)?,
        graph_json: row.get(4)?,
        schema_version: row.get(5)?,
        builtin: row.get::<_, i64>(6)? != 0,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

fn map_tool(row: &Row<'_>) -> rusqlite::Result<WorkflowToolRecord> {
    let kind_str: String = row.get(3)?;
    let cfg_raw: String = row.get(5)?;
    Ok(WorkflowToolRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        kind: WorkflowToolKind::parse(&kind_str).unwrap_or(WorkflowToolKind::Command),
        read_only: row.get::<_, i64>(4)? != 0,
        config: serde_json::from_str(&cfg_raw).unwrap_or(Value::Null),
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

fn map_binding(row: &Row<'_>) -> rusqlite::Result<ProjectWorkflowRecord> {
    let params_raw: String = row.get(7)?;
    let autonomy_raw: String = row.get(8)?;
    Ok(ProjectWorkflowRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        template_id: row.get(2)?,
        name: row.get(3)?,
        enabled: row.get::<_, i64>(4)? != 0,
        pinned_action: row.get::<_, i64>(5)? != 0,
        agent_callable: row.get::<_, i64>(6)? != 0,
        params: serde_json::from_str(&params_raw).unwrap_or_else(|_| Value::Object(Default::default())),
        autonomy: serde_json::from_str(&autonomy_raw)
            .unwrap_or_else(|_| Value::Object(Default::default())),
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

fn map_cursor(row: &Row<'_>) -> rusqlite::Result<TriggerCursorRecord> {
    let state_str: String = row.get(2)?;
    let payload_raw: Option<String> = row.get(3)?;
    Ok(TriggerCursorRecord {
        binding_id: row.get(0)?,
        dedup_key: row.get(1)?,
        state: TriggerCursorState::parse(&state_str).unwrap_or(TriggerCursorState::Ignored),
        payload: payload_raw.and_then(|raw| serde_json::from_str(&raw).ok()),
        seen_at: row.get(4)?,
    })
}

fn map_run(row: &Row<'_>) -> rusqlite::Result<WorkflowRunRecord> {
    let trig_str: String = row.get(4)?;
    let payload_raw: String = row.get(6)?;
    let att_raw: String = row.get(7)?;
    let status_str: String = row.get(10)?;
    Ok(WorkflowRunRecord {
        id: row.get(0)?,
        binding_id: row.get(1)?,
        template_id: row.get(2)?,
        project_id: row.get(3)?,
        trigger_kind: WorkflowTriggerKind::parse(&trig_str).unwrap_or(WorkflowTriggerKind::Action),
        trigger_summary: row.get(5)?,
        trigger_payload: serde_json::from_str(&payload_raw)
            .unwrap_or_else(|_| Value::Object(Default::default())),
        attachments: serde_json::from_str(&att_raw).unwrap_or_default(),
        handoff_session_id: row.get(8)?,
        dry_run: row.get::<_, i64>(9)? != 0,
        status: WorkflowRunStatus::parse(&status_str).unwrap_or(WorkflowRunStatus::Failed),
        error_message: row.get(11)?,
        graph_snapshot: row.get(12)?,
        total_input_tokens: row.get(13)?,
        total_output_tokens: row.get(14)?,
        est_cost_cents: row.get(15)?,
        started_at: row.get(16)?,
        finished_at: row.get(17)?,
    })
}

fn map_step(row: &Row<'_>) -> rusqlite::Result<WorkflowRunStepRecord> {
    let status_str: String = row.get(5)?;
    let ports_raw: String = row.get(6)?;
    let input_raw: Option<String> = row.get(7)?;
    let output_raw: Option<String> = row.get(8)?;
    let trace_raw: Option<String> = row.get(9)?;
    Ok(WorkflowRunStepRecord {
        id: row.get(0)?,
        run_id: row.get(1)?,
        node_id: row.get(2)?,
        node_kind: row.get(3)?,
        attempt: row.get(4)?,
        status: WorkflowStepStatus::parse(&status_str).unwrap_or(WorkflowStepStatus::Failed),
        selected_ports: serde_json::from_str(&ports_raw).unwrap_or_default(),
        input: input_raw.and_then(|s| serde_json::from_str(&s).ok()),
        output: output_raw.and_then(|s| serde_json::from_str(&s).ok()),
        trace: trace_raw.and_then(|s| serde_json::from_str(&s).ok()),
        session_id: row.get(10)?,
        turns_used: row.get(11)?,
        input_tokens: row.get(12)?,
        output_tokens: row.get(13)?,
        est_cost_cents: row.get(14)?,
        error_message: row.get(15)?,
        started_at: row.get(16)?,
        finished_at: row.get(17)?,
    })
}

fn map_approval(row: &Row<'_>) -> rusqlite::Result<WorkflowApprovalRecord> {
    let preview_raw: String = row.get(6)?;
    let status_str: String = row.get(7)?;
    let edited_raw: Option<String> = row.get(8)?;
    Ok(WorkflowApprovalRecord {
        id: row.get(0)?,
        run_id: row.get(1)?,
        step_id: row.get(2)?,
        node_id: row.get(3)?,
        title: row.get(4)?,
        action_kind: row.get(5)?,
        preview: serde_json::from_str(&preview_raw)
            .unwrap_or_else(|_| Value::Object(Default::default())),
        status: WorkflowApprovalStatus::parse(&status_str).unwrap_or(WorkflowApprovalStatus::Expired),
        edited_payload: edited_raw.and_then(|s| serde_json::from_str(&s).ok()),
        created_at: row.get(9)?,
        decided_at: row.get(10)?,
    })
}

fn get_api_backend_locked(conn: &Connection, id: &str) -> Result<Option<ApiBackendRecord>> {
    conn.query_row(
        &format!("SELECT {API_BACKEND_COLUMNS} FROM api_backends WHERE id = ?1"),
        params![id],
        map_api_backend,
    )
    .optional()
    .map_err(Into::into)
}

fn get_template_locked(conn: &Connection, id: &str) -> Result<Option<WorkflowTemplateRecord>> {
    conn.query_row(
        &format!("SELECT {TEMPLATE_COLUMNS} FROM workflow_templates WHERE id = ?1"),
        params![id],
        map_template,
    )
    .optional()
    .map_err(Into::into)
}

fn get_tool_locked(conn: &Connection, id: &str) -> Result<Option<WorkflowToolRecord>> {
    conn.query_row(
        &format!("SELECT {TOOL_COLUMNS} FROM workflow_tools WHERE id = ?1"),
        params![id],
        map_tool,
    )
    .optional()
    .map_err(Into::into)
}

fn get_binding_locked(conn: &Connection, id: &str) -> Result<Option<ProjectWorkflowRecord>> {
    conn.query_row(
        &format!("SELECT {BINDING_COLUMNS} FROM project_workflows WHERE id = ?1"),
        params![id],
        map_binding,
    )
    .optional()
    .map_err(Into::into)
}

fn get_run_locked(conn: &Connection, id: &str) -> Result<Option<WorkflowRunRecord>> {
    conn.query_row(
        &format!("SELECT {RUN_COLUMNS} FROM workflow_runs WHERE id = ?1"),
        params![id],
        map_run,
    )
    .optional()
    .map_err(Into::into)
}

fn get_step_locked(conn: &Connection, id: i64) -> Result<Option<WorkflowRunStepRecord>> {
    conn.query_row(
        &format!("SELECT {STEP_COLUMNS} FROM workflow_run_steps WHERE id = ?1"),
        params![id],
        map_step,
    )
    .optional()
    .map_err(Into::into)
}

fn get_approval_locked(conn: &Connection, id: &str) -> Result<Option<WorkflowApprovalRecord>> {
    conn.query_row(
        &format!("SELECT {APPROVAL_COLUMNS} FROM workflow_approvals WHERE id = ?1"),
        params![id],
        map_approval,
    )
    .optional()
    .map_err(Into::into)
}

fn encode_bounded_json(value: &Value, max_bytes: usize, label: &str) -> Result<String> {
    let encoded = serde_json::to_string(value)?;
    if encoded.len() > max_bytes {
        return Err(CoreError::InvalidInput(format!(
            "{label} exceeds maximum size of {} KiB",
            max_bytes / 1024
        )));
    }
    Ok(encoded)
}

fn validate_template_graph_json(graph_json: &str) -> Result<()> {
    if graph_json.len() > MAX_WORKFLOW_GRAPH_BYTES {
        return Err(CoreError::InvalidInput(format!(
            "Workflow graph exceeds maximum size of {} KiB",
            MAX_WORKFLOW_GRAPH_BYTES / 1024
        )));
    }
    if let Some(kind) = looks_like_raw_secret(graph_json) {
        return Err(CoreError::InvalidInput(format!(
            "Workflow graph appears to contain a raw {kind}; use '{{{{secret.NAME}}}}' instead"
        )));
    }
    let parsed: Value = serde_json::from_str(graph_json)?;
    if !parsed.is_object() {
        return Err(CoreError::InvalidInput(
            "Workflow graph must be a JSON object".to_string(),
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Db methods
// ---------------------------------------------------------------------------

impl Db {
    // -- named secret metadata (names & timestamps only; values live strictly in OS keyring) --

    pub fn list_secret_metadata(&self) -> Result<Vec<SecretMetadata>> {
        let conn = self.lock();
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM kv_state WHERE key = ?1",
                params![KV_KEY_SECRET_METADATA],
                |row| row.get(0),
            )
            .optional()?;
        let mut entries: Vec<SecretMetadata> = raw
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        entries.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
        Ok(entries)
    }

    pub fn upsert_secret_metadata(&self, name: &str) -> Result<SecretMetadata> {
        validate_secret_name(name)?;
        let ts = now_ms();
        let conn = self.lock();
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM kv_state WHERE key = ?1",
                params![KV_KEY_SECRET_METADATA],
                |row| row.get(0),
            )
            .optional()?;
        let mut entries: Vec<SecretMetadata> = raw
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        let meta = SecretMetadata {
            name: name.to_string(),
            updated_at: ts,
        };
        if let Some(existing) = entries.iter_mut().find(|e| e.name == name) {
            existing.updated_at = ts;
        } else {
            entries.push(meta.clone());
        }
        entries.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
        let encoded = serde_json::to_string(&entries)?;
        conn.execute(
            "INSERT INTO kv_state (key, value_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
            params![KV_KEY_SECRET_METADATA, encoded, ts],
        )?;
        Ok(meta)
    }

    pub fn delete_secret_metadata(&self, name: &str) -> Result<bool> {
        let ts = now_ms();
        let conn = self.lock();
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM kv_state WHERE key = ?1",
                params![KV_KEY_SECRET_METADATA],
                |row| row.get(0),
            )
            .optional()?;
        let mut entries: Vec<SecretMetadata> = raw
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        let before = entries.len();
        entries.retain(|e| e.name != name);
        let removed = entries.len() != before;
        if removed {
            let encoded = serde_json::to_string(&entries)?;
            conn.execute(
                "INSERT INTO kv_state (key, value_json, updated_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
                params![KV_KEY_SECRET_METADATA, encoded, ts],
            )?;
        }
        Ok(removed)
    }

    // -- workflow node presets (stored in kv_state; validated free of raw secrets) --

    pub fn list_workflow_presets(&self) -> Result<Vec<WorkflowPresetRecord>> {
        let conn = self.lock();
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM kv_state WHERE key = ?1",
                params![KV_KEY_WORKFLOW_PRESETS],
                |row| row.get(0),
            )
            .optional()?;
        let mut entries: Vec<WorkflowPresetRecord> = raw
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        entries.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
        Ok(entries)
    }

    pub fn create_workflow_preset(&self, input: NewWorkflowPreset) -> Result<WorkflowPresetRecord> {
        let clean_name = input.name.trim();
        if clean_name.is_empty() || clean_name.len() > 80 {
            return Err(CoreError::InvalidInput(
                "Preset name must be between 1 and 80 characters".to_string(),
            ));
        }
        if input.nodes.is_empty() {
            return Err(CoreError::InvalidInput(
                "Preset must include at least one node".to_string(),
            ));
        }
        let payload_check = serde_json::to_string(&(&input.nodes, &input.edges))?;
        if payload_check.len() > MAX_STEP_PAYLOAD_BYTES {
            return Err(CoreError::InvalidInput(
                "Preset payload exceeds maximum allowed size".to_string(),
            ));
        }
        if let Some(kind) = looks_like_raw_secret(&payload_check) {
            return Err(CoreError::InvalidInput(format!(
                "Preset appears to contain a raw {kind}; use '{{{{secret.NAME}}}}' instead"
            )));
        }
        let ts = now_ms();
        let conn = self.lock();
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM kv_state WHERE key = ?1",
                params![KV_KEY_WORKFLOW_PRESETS],
                |row| row.get(0),
            )
            .optional()?;
        let mut entries: Vec<WorkflowPresetRecord> = raw
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        if entries.len() >= MAX_WORKFLOW_PRESETS {
            return Err(CoreError::InvalidInput(format!(
                "Maximum of {MAX_WORKFLOW_PRESETS} workflow presets reached"
            )));
        }
        let rec = WorkflowPresetRecord {
            id: input.id,
            name: clean_name.to_string(),
            description: input.description.trim().to_string(),
            nodes: input.nodes,
            edges: input.edges,
            created_at: ts,
            updated_at: ts,
        };
        entries.push(rec.clone());
        entries.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
        let encoded = serde_json::to_string(&entries)?;
        conn.execute(
            "INSERT INTO kv_state (key, value_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
            params![KV_KEY_WORKFLOW_PRESETS, encoded, ts],
        )?;
        Ok(rec)
    }

    pub fn delete_workflow_preset(&self, id: &str) -> Result<bool> {
        let ts = now_ms();
        let conn = self.lock();
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM kv_state WHERE key = ?1",
                params![KV_KEY_WORKFLOW_PRESETS],
                |row| row.get(0),
            )
            .optional()?;
        let mut entries: Vec<WorkflowPresetRecord> = raw
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        let before = entries.len();
        entries.retain(|e| e.id != id);
        let removed = entries.len() != before;
        if removed {
            let encoded = serde_json::to_string(&entries)?;
            conn.execute(
                "INSERT INTO kv_state (key, value_json, updated_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
                params![KV_KEY_WORKFLOW_PRESETS, encoded, ts],
            )?;
        }
        Ok(removed)
    }

    // -- api_backends --

    pub fn create_api_backend(&self, input: NewApiBackend) -> Result<ApiBackendRecord> {
        let (clean_name, clean_url, clean_secret) = validate_backend_fields(
            &input.name,
            input.kind,
            input.base_url.as_deref(),
            input.secret_ref.as_deref(),
            input.max_concurrent,
            input.daily_spend_cap_cents,
        )?;
        let default_model = input
            .default_model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let models_json = serde_json::to_string(&input.models)?;
        let pricing_json = serde_json::to_string(&input.pricing)?;
        let provider_config_json = encode_provider_config(&input.provider_config)?;
        let ts = now_ms();
        let conn = self.lock();
        conn.execute(
            "INSERT INTO api_backends
                (id, name, kind, base_url, secret_ref, default_model, models_json, max_concurrent, daily_spend_cap_cents, pricing_json, provider_config_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
            params![
                input.id,
                clean_name,
                input.kind.as_str(),
                clean_url,
                clean_secret,
                default_model,
                models_json,
                input.max_concurrent,
                input.daily_spend_cap_cents,
                pricing_json,
                provider_config_json,
                ts,
            ],
        )?;
        get_api_backend_locked(&conn, &input.id)?
            .ok_or_else(|| CoreError::NotFound(format!("api_backend {}", input.id)))
    }

    pub fn get_api_backend(&self, id: &str) -> Result<Option<ApiBackendRecord>> {
        let conn = self.lock();
        get_api_backend_locked(&conn, id)
    }

    pub fn get_api_backend_by_name(&self, name: &str) -> Result<Option<ApiBackendRecord>> {
        let conn = self.lock();
        conn.query_row(
            &format!("SELECT {API_BACKEND_COLUMNS} FROM api_backends WHERE name = ?1"),
            params![name],
            map_api_backend,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn list_api_backends(&self) -> Result<Vec<ApiBackendRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {API_BACKEND_COLUMNS} FROM api_backends ORDER BY name COLLATE NOCASE ASC"
        ))?;
        let rows = stmt.query_map([], map_api_backend)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
    }

    pub fn update_api_backend(
        &self,
        id: &str,
        patch: ApiBackendPatch,
    ) -> Result<Option<ApiBackendRecord>> {
        let conn = self.lock();
        let Some(current) = get_api_backend_locked(&conn, id)? else {
            return Ok(None);
        };
        let name = patch.name.unwrap_or(current.name);
        let kind = patch.kind.unwrap_or(current.kind);
        let base_url = match patch.base_url {
            Some(v) => v,
            None => current.base_url,
        };
        let secret_ref = match patch.secret_ref {
            Some(v) => v,
            None => current.secret_ref,
        };
        let default_model = match patch.default_model {
            Some(v) => v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
            None => current.default_model,
        };
        let models = patch.models.unwrap_or(current.models);
        let max_concurrent = patch.max_concurrent.unwrap_or(current.max_concurrent);
        let daily_spend_cap_cents = match patch.daily_spend_cap_cents {
            Some(v) => v,
            None => current.daily_spend_cap_cents,
        };
        let pricing = patch.pricing.unwrap_or(current.pricing);
        let provider_config = patch.provider_config.unwrap_or(current.provider_config);

        let (clean_name, clean_url, clean_secret) = validate_backend_fields(
            &name,
            kind,
            base_url.as_deref(),
            secret_ref.as_deref(),
            max_concurrent,
            daily_spend_cap_cents,
        )?;
        let models_json = serde_json::to_string(&models)?;
        let pricing_json = serde_json::to_string(&pricing)?;
        let provider_config_json = encode_provider_config(&provider_config)?;
        let ts = now_ms();
        conn.execute(
            "UPDATE api_backends
             SET name = ?1, kind = ?2, base_url = ?3, secret_ref = ?4, default_model = ?5,
                 models_json = ?6, max_concurrent = ?7, daily_spend_cap_cents = ?8,
                 pricing_json = ?9, provider_config_json = ?10, updated_at = ?11
             WHERE id = ?12",
            params![
                clean_name,
                kind.as_str(),
                clean_url,
                clean_secret,
                default_model,
                models_json,
                max_concurrent,
                daily_spend_cap_cents,
                pricing_json,
                provider_config_json,
                ts,
                id,
            ],
        )?;
        get_api_backend_locked(&conn, id)
    }

    pub fn delete_api_backend(&self, id: &str) -> Result<bool> {
        let conn = self.lock();
        let rows = conn.execute("DELETE FROM api_backends WHERE id = ?1", params![id])?;
        Ok(rows > 0)
    }

    // -- workflow_templates --

    pub fn create_workflow_template(
        &self,
        input: NewWorkflowTemplate,
    ) -> Result<WorkflowTemplateRecord> {
        let clean_slug = input.slug.trim();
        let clean_name = input.name.trim();
        if clean_slug.is_empty() || clean_name.is_empty() {
            return Err(CoreError::InvalidInput(
                "Template slug and name must not be empty".to_string(),
            ));
        }
        validate_template_graph_json(&input.graph_json)?;
        let ts = now_ms();
        let conn = self.lock();
        conn.execute(
            "INSERT INTO workflow_templates
                (id, slug, name, description, graph_json, schema_version, builtin, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
            params![
                input.id,
                clean_slug,
                clean_name,
                input.description.trim(),
                input.graph_json,
                input.schema_version,
                i64::from(input.builtin),
                ts,
            ],
        )?;
        get_template_locked(&conn, &input.id)?
            .ok_or_else(|| CoreError::NotFound(format!("workflow_template {}", input.id)))
    }

    pub fn get_workflow_template(&self, id: &str) -> Result<Option<WorkflowTemplateRecord>> {
        let conn = self.lock();
        get_template_locked(&conn, id)
    }

    pub fn get_workflow_template_by_slug(
        &self,
        slug: &str,
    ) -> Result<Option<WorkflowTemplateRecord>> {
        let conn = self.lock();
        conn.query_row(
            &format!("SELECT {TEMPLATE_COLUMNS} FROM workflow_templates WHERE slug = ?1"),
            params![slug],
            map_template,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn list_workflow_templates(&self) -> Result<Vec<WorkflowTemplateRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {TEMPLATE_COLUMNS} FROM workflow_templates ORDER BY builtin DESC, name COLLATE NOCASE ASC"
        ))?;
        let rows = stmt.query_map([], map_template)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
    }

    pub fn update_workflow_template(
        &self,
        id: &str,
        patch: WorkflowTemplatePatch,
    ) -> Result<Option<WorkflowTemplateRecord>> {
        let conn = self.lock();
        let Some(current) = get_template_locked(&conn, id)? else {
            return Ok(None);
        };
        let slug = patch.slug.unwrap_or(current.slug).trim().to_string();
        let name = patch.name.unwrap_or(current.name).trim().to_string();
        if slug.is_empty() || name.is_empty() {
            return Err(CoreError::InvalidInput(
                "Template slug and name must not be empty".to_string(),
            ));
        }
        let description = patch
            .description
            .unwrap_or(current.description)
            .trim()
            .to_string();
        let graph_json = patch.graph_json.unwrap_or(current.graph_json);
        validate_template_graph_json(&graph_json)?;
        let schema_version = patch.schema_version.unwrap_or(current.schema_version);
        let ts = now_ms();
        conn.execute(
            "UPDATE workflow_templates
             SET slug = ?1, name = ?2, description = ?3, graph_json = ?4, schema_version = ?5, updated_at = ?6
             WHERE id = ?7",
            params![slug, name, description, graph_json, schema_version, ts, id],
        )?;
        get_template_locked(&conn, id)
    }

    pub fn delete_workflow_template(&self, id: &str) -> Result<bool> {
        let conn = self.lock();
        let rows = conn.execute("DELETE FROM workflow_templates WHERE id = ?1", params![id])?;
        Ok(rows > 0)
    }

    // -- workflow_tools --

    pub fn create_workflow_tool(&self, input: NewWorkflowTool) -> Result<WorkflowToolRecord> {
        let name = input.name.trim();
        if name.is_empty() || name.len() > 80 {
            return Err(CoreError::InvalidInput(
                "Tool name must be between 1 and 80 characters".to_string(),
            ));
        }
        let config_json = encode_bounded_json(&input.config, MAX_STEP_PAYLOAD_BYTES, "Tool config")?;
        if let Some(kind) = looks_like_raw_secret(&config_json) {
            return Err(CoreError::InvalidInput(format!(
                "Tool config appears to contain a raw {kind}; use '{{{{secret.NAME}}}}' instead"
            )));
        }
        let ts = now_ms();
        let conn = self.lock();
        conn.execute(
            "INSERT INTO workflow_tools
                (id, name, description, kind, read_only, config_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![
                input.id,
                name,
                input.description.trim(),
                input.kind.as_str(),
                i64::from(input.read_only),
                config_json,
                ts,
            ],
        )?;
        get_tool_locked(&conn, &input.id)?
            .ok_or_else(|| CoreError::NotFound(format!("workflow_tool {}", input.id)))
    }

    pub fn get_workflow_tool(&self, id: &str) -> Result<Option<WorkflowToolRecord>> {
        let conn = self.lock();
        get_tool_locked(&conn, id)
    }

    pub fn get_workflow_tool_by_name(&self, name: &str) -> Result<Option<WorkflowToolRecord>> {
        let conn = self.lock();
        conn.query_row(
            &format!("SELECT {TOOL_COLUMNS} FROM workflow_tools WHERE name = ?1"),
            params![name],
            map_tool,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn list_workflow_tools(&self) -> Result<Vec<WorkflowToolRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {TOOL_COLUMNS} FROM workflow_tools ORDER BY name COLLATE NOCASE ASC"
        ))?;
        let rows = stmt.query_map([], map_tool)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
    }

    pub fn update_workflow_tool(
        &self,
        id: &str,
        patch: WorkflowToolPatch,
    ) -> Result<Option<WorkflowToolRecord>> {
        let conn = self.lock();
        let Some(current) = get_tool_locked(&conn, id)? else {
            return Ok(None);
        };
        let name = patch.name.unwrap_or(current.name).trim().to_string();
        if name.is_empty() || name.len() > 80 {
            return Err(CoreError::InvalidInput(
                "Tool name must be between 1 and 80 characters".to_string(),
            ));
        }
        let description = patch
            .description
            .unwrap_or(current.description)
            .trim()
            .to_string();
        let kind = patch.kind.unwrap_or(current.kind);
        let read_only = patch.read_only.unwrap_or(current.read_only);
        let config = patch.config.unwrap_or(current.config);
        let config_json = encode_bounded_json(&config, MAX_STEP_PAYLOAD_BYTES, "Tool config")?;
        if let Some(secret_kind) = looks_like_raw_secret(&config_json) {
            return Err(CoreError::InvalidInput(format!(
                "Tool config appears to contain a raw {secret_kind}; use '{{{{secret.NAME}}}}' instead"
            )));
        }
        let ts = now_ms();
        conn.execute(
            "UPDATE workflow_tools
             SET name = ?1, description = ?2, kind = ?3, read_only = ?4, config_json = ?5, updated_at = ?6
             WHERE id = ?7",
            params![name, description, kind.as_str(), i64::from(read_only), config_json, ts, id],
        )?;
        get_tool_locked(&conn, id)
    }

    pub fn delete_workflow_tool(&self, id: &str) -> Result<bool> {
        let conn = self.lock();
        let rows = conn.execute("DELETE FROM workflow_tools WHERE id = ?1", params![id])?;
        Ok(rows > 0)
    }

    // -- project_workflows --

    pub fn create_project_workflow(
        &self,
        input: NewProjectWorkflow,
    ) -> Result<ProjectWorkflowRecord> {
        let name = input.name.trim();
        if name.is_empty() || name.len() > 120 {
            return Err(CoreError::InvalidInput(
                "Binding name must be between 1 and 120 characters".to_string(),
            ));
        }
        let params_json = encode_bounded_json(&input.params, MAX_STEP_PAYLOAD_BYTES, "Binding params")?;
        let autonomy_json =
            encode_bounded_json(&input.autonomy, MAX_STEP_PAYLOAD_BYTES, "Binding autonomy")?;
        let ts = now_ms();
        let conn = self.lock();
        conn.execute(
            "INSERT INTO project_workflows
                (id, project_id, template_id, name, enabled, pinned_action, agent_callable, params_json, autonomy_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
            params![
                input.id,
                input.project_id,
                input.template_id,
                name,
                i64::from(input.enabled),
                i64::from(input.pinned_action),
                i64::from(input.agent_callable),
                params_json,
                autonomy_json,
                ts,
            ],
        )?;
        get_binding_locked(&conn, &input.id)?
            .ok_or_else(|| CoreError::NotFound(format!("project_workflow {}", input.id)))
    }

    pub fn get_project_workflow(&self, id: &str) -> Result<Option<ProjectWorkflowRecord>> {
        let conn = self.lock();
        get_binding_locked(&conn, id)
    }

    pub fn list_project_workflows(
        &self,
        project_id: Option<&str>,
    ) -> Result<Vec<ProjectWorkflowRecord>> {
        let conn = self.lock();
        if let Some(pid) = project_id {
            let mut stmt = conn.prepare(&format!(
                "SELECT {BINDING_COLUMNS} FROM project_workflows WHERE project_id = ?1 ORDER BY updated_at DESC"
            ))?;
            let rows = stmt.query_map(params![pid], map_binding)?;
            rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
        } else {
            let mut stmt = conn.prepare(&format!(
                "SELECT {BINDING_COLUMNS} FROM project_workflows ORDER BY updated_at DESC"
            ))?;
            let rows = stmt.query_map([], map_binding)?;
            rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
        }
    }

    pub fn update_project_workflow(
        &self,
        id: &str,
        patch: ProjectWorkflowPatch,
    ) -> Result<Option<ProjectWorkflowRecord>> {
        let conn = self.lock();
        let Some(current) = get_binding_locked(&conn, id)? else {
            return Ok(None);
        };
        let project_id = match patch.project_id {
            Some(v) => v,
            None => current.project_id,
        };
        let template_id = patch.template_id.unwrap_or(current.template_id);
        let name = patch.name.unwrap_or(current.name).trim().to_string();
        if name.is_empty() || name.len() > 120 {
            return Err(CoreError::InvalidInput(
                "Binding name must be between 1 and 120 characters".to_string(),
            ));
        }
        let enabled = patch.enabled.unwrap_or(current.enabled);
        let pinned_action = patch.pinned_action.unwrap_or(current.pinned_action);
        let agent_callable = patch.agent_callable.unwrap_or(current.agent_callable);
        let params_val = patch.params.unwrap_or(current.params);
        let autonomy_val = patch.autonomy.unwrap_or(current.autonomy);
        let params_json = encode_bounded_json(&params_val, MAX_STEP_PAYLOAD_BYTES, "Binding params")?;
        let autonomy_json =
            encode_bounded_json(&autonomy_val, MAX_STEP_PAYLOAD_BYTES, "Binding autonomy")?;
        let ts = now_ms();
        conn.execute(
            "UPDATE project_workflows
             SET project_id = ?1, template_id = ?2, name = ?3, enabled = ?4, pinned_action = ?5,
                 agent_callable = ?6, params_json = ?7, autonomy_json = ?8, updated_at = ?9
             WHERE id = ?10",
            params![
                project_id,
                template_id,
                name,
                i64::from(enabled),
                i64::from(pinned_action),
                i64::from(agent_callable),
                params_json,
                autonomy_json,
                ts,
                id,
            ],
        )?;
        get_binding_locked(&conn, id)
    }

    pub fn delete_project_workflow(&self, id: &str) -> Result<bool> {
        let conn = self.lock();
        let rows = conn.execute("DELETE FROM project_workflows WHERE id = ?1", params![id])?;
        Ok(rows > 0)
    }

    // -- trigger_cursors --

    pub fn upsert_trigger_cursor(
        &self,
        input: UpsertTriggerCursor,
    ) -> Result<TriggerCursorRecord> {
        let payload_json = input
            .payload
            .as_ref()
            .map(|v| encode_bounded_json(v, MAX_STEP_PAYLOAD_BYTES, "Trigger cursor payload"))
            .transpose()?;
        let ts = now_ms();
        let conn = self.lock();
        conn.execute(
            "INSERT INTO trigger_cursors (binding_id, dedup_key, state, payload_json, seen_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(binding_id, dedup_key) DO UPDATE SET
                state = excluded.state,
                payload_json = excluded.payload_json,
                seen_at = excluded.seen_at",
            params![
                input.binding_id,
                input.dedup_key,
                input.state.as_str(),
                payload_json,
                ts,
            ],
        )?;
        conn.query_row(
            "SELECT binding_id, dedup_key, state, payload_json, seen_at
             FROM trigger_cursors WHERE binding_id = ?1 AND dedup_key = ?2",
            params![input.binding_id, input.dedup_key],
            map_cursor,
        )
        .map_err(Into::into)
    }

    pub fn get_trigger_cursor(
        &self,
        binding_id: &str,
        dedup_key: &str,
    ) -> Result<Option<TriggerCursorRecord>> {
        let conn = self.lock();
        conn.query_row(
            "SELECT binding_id, dedup_key, state, payload_json, seen_at
             FROM trigger_cursors WHERE binding_id = ?1 AND dedup_key = ?2",
            params![binding_id, dedup_key],
            map_cursor,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn list_trigger_cursors(&self, binding_id: &str) -> Result<Vec<TriggerCursorRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT binding_id, dedup_key, state, payload_json, seen_at
             FROM trigger_cursors WHERE binding_id = ?1 ORDER BY seen_at DESC",
        )?;
        let rows = stmt.query_map(params![binding_id], map_cursor)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
    }

    /// Reads an arbitrary JSON blob from `kv_state` under a workflow-scoped key.
    pub fn get_workflow_kv_json(&self, key: &str) -> Result<Option<Value>> {
        let conn = self.lock();
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM kv_state WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?;
        Ok(raw.and_then(|s| serde_json::from_str(&s).ok()))
    }

    /// Writes an arbitrary bounded JSON blob to `kv_state` under a workflow-scoped key.
    pub fn set_workflow_kv_json(&self, key: &str, value: &Value) -> Result<()> {
        let encoded = encode_bounded_json(value, MAX_STEP_PAYLOAD_BYTES, "Workflow KV state")?;
        let ts = now_ms();
        let conn = self.lock();
        conn.execute(
            "INSERT INTO kv_state (key, value_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
            params![key, encoded, ts],
        )?;
        Ok(())
    }

    // -- workflow_runs --

    pub fn create_workflow_run(&self, input: NewWorkflowRun) -> Result<WorkflowRunRecord> {
        let trigger_payload = encode_bounded_json(
            &input.trigger_payload,
            MAX_STEP_PAYLOAD_BYTES,
            "Trigger payload",
        )?;
        let attachments_json = serde_json::to_string(&input.attachments)?;
        let ts = now_ms();
        let finished_at = input.status.is_terminal().then_some(ts);
        let conn = self.lock();
        conn.execute(
            "INSERT INTO workflow_runs
                (id, binding_id, template_id, project_id, trigger_kind, trigger_summary, trigger_payload,
                 attachments_json, dry_run, status, graph_snapshot, started_at, finished_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                input.id,
                input.binding_id,
                input.template_id,
                input.project_id,
                input.trigger_kind.as_str(),
                input.trigger_summary,
                trigger_payload,
                attachments_json,
                i64::from(input.dry_run),
                input.status.as_str(),
                input.graph_snapshot,
                ts,
                finished_at,
            ],
        )?;
        get_run_locked(&conn, &input.id)?
            .ok_or_else(|| CoreError::NotFound(format!("workflow_run {}", input.id)))
    }

    pub fn get_workflow_run(&self, id: &str) -> Result<Option<WorkflowRunRecord>> {
        let conn = self.lock();
        get_run_locked(&conn, id)
    }

    pub fn list_workflow_runs(&self, query: &WorkflowRunListQuery) -> Result<Vec<WorkflowRunRecord>> {
        let conn = self.lock();
        let mut clauses = Vec::new();
        let mut values: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(ref project_id) = query.project_id {
            clauses.push(format!("project_id = ?{}", values.len() + 1));
            values.push(rusqlite::types::Value::Text(project_id.clone()));
        }
        if let Some(ref binding_id) = query.binding_id {
            clauses.push(format!("binding_id = ?{}", values.len() + 1));
            values.push(rusqlite::types::Value::Text(binding_id.clone()));
        }
        if let Some(status) = query.status {
            clauses.push(format!("status = ?{}", values.len() + 1));
            values.push(rusqlite::types::Value::Text(status.as_str().to_string()));
        }
        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", clauses.join(" AND "))
        };
        let limit = query.limit.unwrap_or(100).clamp(1, 500) as i64;
        values.push(rusqlite::types::Value::Integer(limit));
        let sql = format!(
            "SELECT {RUN_COLUMNS} FROM workflow_runs {where_sql} ORDER BY started_at DESC LIMIT ?{}",
            values.len()
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(values.iter()), map_run)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
    }

    pub fn update_workflow_run_status(
        &self,
        id: &str,
        status: WorkflowRunStatus,
        error_message: Option<&str>,
    ) -> Result<Option<WorkflowRunRecord>> {
        let conn = self.lock();
        let finished_at = status.is_terminal().then(now_ms);
        let updated = conn.execute(
            "UPDATE workflow_runs
             SET status = ?1,
                 error_message = ?2,
                 finished_at = CASE WHEN ?3 IS NOT NULL THEN ?3 ELSE finished_at END
             WHERE id = ?4",
            params![status.as_str(), error_message, finished_at, id],
        )?;
        if updated == 0 {
            return Ok(None);
        }
        get_run_locked(&conn, id)
    }

    pub fn add_workflow_run_usage(
        &self,
        id: &str,
        input_tokens: i64,
        output_tokens: i64,
        est_cost_cents: i64,
    ) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "UPDATE workflow_runs
             SET total_input_tokens = total_input_tokens + ?1,
                 total_output_tokens = total_output_tokens + ?2,
                 est_cost_cents = est_cost_cents + ?3
             WHERE id = ?4",
            params![input_tokens, output_tokens, est_cost_cents, id],
        )?;
        Ok(())
    }

    pub fn set_workflow_run_handoff_session(&self, id: &str, session_id: &str) -> Result<bool> {
        let conn = self.lock();
        let updated = conn.execute(
            "UPDATE workflow_runs SET handoff_session_id = ?1 WHERE id = ?2",
            params![session_id, id],
        )?;
        Ok(updated > 0)
    }

    pub fn workflow_spend_cents_since(&self, since_ms: i64) -> Result<i64> {
        let conn = self.lock();
        let sum: i64 = conn.query_row(
            "SELECT COALESCE(SUM(est_cost_cents), 0) FROM workflow_runs WHERE started_at >= ?1",
            params![since_ms],
            |row| row.get(0),
        )?;
        Ok(sum)
    }

    // -- workflow_run_steps --

    pub fn create_workflow_run_step(
        &self,
        input: NewWorkflowRunStep,
    ) -> Result<WorkflowRunStepRecord> {
        let input_json = input
            .input
            .as_ref()
            .map(|v| encode_bounded_json(v, MAX_STEP_PAYLOAD_BYTES, "Step input"))
            .transpose()?;
        let started_at = matches!(input.status, WorkflowStepStatus::Running).then(now_ms);
        let conn = self.lock();
        conn.execute(
            "INSERT INTO workflow_run_steps
                (run_id, node_id, node_kind, attempt, status, input_json, session_id, started_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                input.run_id,
                input.node_id,
                input.node_kind,
                input.attempt,
                input.status.as_str(),
                input_json,
                input.session_id,
                started_at,
            ],
        )?;
        let id = conn.last_insert_rowid();
        get_step_locked(&conn, id)?
            .ok_or_else(|| CoreError::NotFound(format!("workflow_run_step {id}")))
    }

    pub fn get_workflow_run_step(&self, step_id: i64) -> Result<Option<WorkflowRunStepRecord>> {
        let conn = self.lock();
        get_step_locked(&conn, step_id)
    }

    pub fn list_workflow_run_steps(&self, run_id: &str) -> Result<Vec<WorkflowRunStepRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {STEP_COLUMNS} FROM workflow_run_steps WHERE run_id = ?1 ORDER BY id ASC"
        ))?;
        let rows = stmt.query_map(params![run_id], map_step)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
    }

    /// Updates the in-flight `trace_json` checkpoint on an active step without altering its status.
    /// Used by async cloud managed agents to persist `remote_id` immediately so polling survives
    /// daemon restarts.
    pub fn update_workflow_run_step_trace(&self, step_id: i64, trace: &Value) -> Result<bool> {
        let trace_json = encode_bounded_json(trace, MAX_STEP_PAYLOAD_BYTES, "Step trace")?;
        let conn = self.lock();
        let updated = conn.execute(
            "UPDATE workflow_run_steps SET trace_json = ?1 WHERE id = ?2",
            params![trace_json, step_id],
        )?;
        Ok(updated > 0)
    }

    pub fn finish_workflow_run_step(
        &self,
        step_id: i64,
        finish: FinishWorkflowRunStep,
    ) -> Result<Option<WorkflowRunStepRecord>> {
        let conn = self.lock();
        let status = finish.status.unwrap_or(WorkflowStepStatus::Succeeded);
        let selected_ports = serde_json::to_string(&finish.selected_ports)?;
        let output_json = finish
            .output
            .as_ref()
            .map(|v| encode_bounded_json(v, MAX_STEP_PAYLOAD_BYTES, "Step output"))
            .transpose()?;
        let trace_json = finish
            .trace
            .as_ref()
            .map(|v| encode_bounded_json(v, MAX_STEP_PAYLOAD_BYTES, "Step trace"))
            .transpose()?;
        let ts = now_ms();
        let finished_at = matches!(
            status,
            WorkflowStepStatus::Succeeded
                | WorkflowStepStatus::Failed
                | WorkflowStepStatus::Skipped
                | WorkflowStepStatus::Cancelled
        )
        .then_some(ts);
        let updated = conn.execute(
            "UPDATE workflow_run_steps
             SET status = ?1, selected_ports = ?2, output_json = ?3, trace_json = ?4,
                 session_id = COALESCE(?5, session_id), turns_used = ?6, input_tokens = ?7,
                 output_tokens = ?8, est_cost_cents = ?9, error_message = ?10,
                 started_at = COALESCE(started_at, ?11), finished_at = COALESCE(?12, finished_at)
             WHERE id = ?13",
            params![
                status.as_str(),
                selected_ports,
                output_json,
                trace_json,
                finish.session_id,
                finish.turns_used,
                finish.input_tokens,
                finish.output_tokens,
                finish.est_cost_cents,
                finish.error_message,
                ts,
                finished_at,
                step_id,
            ],
        )?;
        if updated == 0 {
            return Ok(None);
        }
        get_step_locked(&conn, step_id)
    }

    // -- workflow_approvals --

    pub fn create_workflow_approval(
        &self,
        input: NewWorkflowApproval,
    ) -> Result<WorkflowApprovalRecord> {
        let preview_json =
            encode_bounded_json(&input.preview, MAX_STEP_PAYLOAD_BYTES, "Approval preview")?;
        let ts = now_ms();
        let conn = self.lock();
        conn.execute(
            "INSERT INTO workflow_approvals
                (id, run_id, step_id, node_id, title, action_kind, preview_json, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', ?8)",
            params![
                input.id,
                input.run_id,
                input.step_id,
                input.node_id,
                input.title,
                input.action_kind,
                preview_json,
                ts,
            ],
        )?;
        get_approval_locked(&conn, &input.id)?
            .ok_or_else(|| CoreError::NotFound(format!("workflow_approval {}", input.id)))
    }

    pub fn get_workflow_approval(&self, id: &str) -> Result<Option<WorkflowApprovalRecord>> {
        let conn = self.lock();
        get_approval_locked(&conn, id)
    }

    pub fn list_workflow_approvals(
        &self,
        status: Option<WorkflowApprovalStatus>,
    ) -> Result<Vec<WorkflowApprovalRecord>> {
        let conn = self.lock();
        if let Some(st) = status {
            let mut stmt = conn.prepare(&format!(
                "SELECT {APPROVAL_COLUMNS} FROM workflow_approvals WHERE status = ?1 ORDER BY created_at DESC"
            ))?;
            let rows = stmt.query_map(params![st.as_str()], map_approval)?;
            rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
        } else {
            let mut stmt = conn.prepare(&format!(
                "SELECT {APPROVAL_COLUMNS} FROM workflow_approvals ORDER BY created_at DESC"
            ))?;
            let rows = stmt.query_map([], map_approval)?;
            rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
        }
    }

    /// Atomically transitions a `pending` approval gate to `approved`, `rejected`, or `expired`.
    /// Returns `InvalidInput` if the target status is `pending` or the approval was already decided.
    pub fn decide_workflow_approval(
        &self,
        id: &str,
        decision: DecideWorkflowApproval,
    ) -> Result<Option<WorkflowApprovalRecord>> {
        if decision.status == WorkflowApprovalStatus::Pending {
            return Err(CoreError::InvalidInput(
                "Approval decision must be approved, rejected, or expired".to_string(),
            ));
        }
        let edited_json = decision
            .edited_payload
            .as_ref()
            .map(|v| encode_bounded_json(v, MAX_STEP_PAYLOAD_BYTES, "Edited approval payload"))
            .transpose()?;
        let ts = now_ms();
        let conn = self.lock();
        let Some(existing) = get_approval_locked(&conn, id)? else {
            return Ok(None);
        };
        if existing.status != WorkflowApprovalStatus::Pending {
            return Err(CoreError::InvalidInput(format!(
                "Approval {id} is already {}",
                existing.status.as_str()
            )));
        }
        conn.execute(
            "UPDATE workflow_approvals
             SET status = ?1, edited_payload = ?2, decided_at = ?3
             WHERE id = ?4 AND status = 'pending'",
            params![decision.status.as_str(), edited_json, ts, id],
        )?;
        get_approval_locked(&conn, id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::NewSession;
    use crate::git::GitSnapshot;
    use crate::types::{HarnessKind, SessionKind, SessionStatus, TitleSource};
    use serde_json::json;

    #[test]
    fn secret_ref_accepts_keyring_and_env_and_rejects_raw_keys() {
        assert_eq!(
            SecretRef::parse("{{secret.anthropic_api_key}}").unwrap(),
            SecretRef::Keyring("anthropic_api_key".to_string())
        );
        assert_eq!(
            SecretRef::parse("env:ANTHROPIC_API_KEY").unwrap(),
            SecretRef::Env("ANTHROPIC_API_KEY".to_string())
        );
        assert_eq!(
            SecretRef::Keyring("gemini.prod-1".to_string()).as_ref_string(),
            "{{secret.gemini.prod-1}}"
        );

        for invalid in [
            "",
            "sk-ant-api03-1234567890abcdef",
            "AIzaSyD1234567890abcdef",
            "{{secret.}}",
            "{{secret.1starts_with_digit}}",
            "{{secret.bad space}}",
            "env:1BAD",
            "env:BAD-DASH",
        ] {
            assert!(
                SecretRef::parse(invalid).is_err(),
                "expected SecretRef::parse({invalid:?}) to fail"
            );
        }
    }

    #[test]
    fn extract_placeholders_and_scrub_secrets_from_text_and_json() {
        let names = extract_secret_placeholders(
            "Authorization: Bearer {{secret.local_api_token}} X-Key: {{secret.anthropic_api_key}} {{secret.local_api_token}}",
        );
        assert_eq!(names, vec!["anthropic_api_key", "local_api_token"]);

        let mut scrubber = SecretScrubber::new();
        scrubber.add_secret("sk-ant-super-secret-token");
        scrubber.add_secret("sk-ant-super-secret");
        scrubber.add_secret("ab"); // too short; ignored

        assert_eq!(
            scrubber.scrub_str("header sk-ant-super-secret-token and ab ok"),
            "header [REDACTED] and ab ok"
        );
        let scrubbed_json = scrubber.scrub_json(&json!({
            "msg": "failed with sk-ant-super-secret-token",
            "nested": ["ok", "leaked sk-ant-super-secret"],
            "count": 3
        }));
        assert_eq!(
            scrubbed_json,
            json!({
                "msg": "failed with [REDACTED]",
                "nested": ["ok", "leaked [REDACTED]"],
                "count": 3
            })
        );
    }

    #[test]
    fn migration_v4_crud_and_restart_reconciliation_preserve_waiting_approvals() {
        let db = Db::open_in_memory().unwrap();
        let proj = db
            .upsert_project("demo", "Demo", "/tmp/demo", None)
            .unwrap();

        // API backend validation & CRUD
        assert!(
            db.create_api_backend(NewApiBackend {
                id: "bad-1".to_string(),
                name: "bad".to_string(),
                kind: ApiBackendKind::AnthropicMessages,
                base_url: None,
                secret_ref: Some("sk-ant-api03-rawkey1234567890".to_string()),
                default_model: None,
                models: vec![],
                max_concurrent: 2,
                daily_spend_cap_cents: None,
                pricing: BTreeMap::new(),
                provider_config: BTreeMap::new(),
            })
            .is_err()
        );
        assert!(
            db.create_api_backend(NewApiBackend {
                id: "bad-2".to_string(),
                name: "local-no-url".to_string(),
                kind: ApiBackendKind::OpenaiCompatible,
                base_url: None,
                secret_ref: None,
                default_model: None,
                models: vec![],
                max_concurrent: 1,
                daily_spend_cap_cents: None,
                pricing: BTreeMap::new(),
                provider_config: BTreeMap::new(),
            })
            .is_err()
        );

        let mut provider_cfg = BTreeMap::new();
        provider_cfg.insert("reasoning_effort".to_string(), json!("medium"));
        let backend = db
            .create_api_backend(NewApiBackend {
                id: "local-1".to_string(),
                name: "local-llm".to_string(),
                kind: ApiBackendKind::OpenaiCompatible,
                base_url: Some("http://127.0.0.1:8000/".to_string()),
                secret_ref: Some("{{secret.local_api_token}}".to_string()),
                default_model: Some("qwen3-coder".to_string()),
                models: vec!["qwen3-coder".to_string()],
                max_concurrent: 1,
                daily_spend_cap_cents: Some(0),
                pricing: BTreeMap::new(),
                provider_config: provider_cfg,
            })
            .unwrap();
        assert_eq!(backend.base_url.as_deref(), Some("http://127.0.0.1:8000"));
        assert_eq!(backend.provider_config.get("reasoning_effort"), Some(&json!("medium")));
        assert_eq!(db.list_api_backends().unwrap().len(), 1);

        // Template, tool, binding, cursor
        let tpl = db
            .create_workflow_template(NewWorkflowTemplate {
                id: "tpl-pr".to_string(),
                slug: "pr-review-gate".to_string(),
                name: "PR Review Gate".to_string(),
                description: "Review PRs".to_string(),
                graph_json: json!({"schema_version": 1, "nodes": [], "edges": []}).to_string(),
                schema_version: 1,
                builtin: true,
            })
            .unwrap();
        assert!(tpl.builtin);

        let tool = db
            .create_workflow_tool(NewWorkflowTool {
                id: "tool-1".to_string(),
                name: "tracker.read".to_string(),
                description: "Read issues".to_string(),
                kind: WorkflowToolKind::Http,
                read_only: true,
                config: json!({"url": "https://example.invalid/api", "auth": "{{secret.tracker}}"}),
            })
            .unwrap();
        assert_eq!(tool.name, "tracker.read");

        let binding = db
            .create_project_workflow(NewProjectWorkflow {
                id: "bind-1".to_string(),
                project_id: Some(proj.id.clone()),
                template_id: tpl.id.clone(),
                name: "Demo PR Review".to_string(),
                enabled: true,
                pinned_action: false,
                agent_callable: false,
                params: json!({"branch": "main"}),
                autonomy: json!({}),
            })
            .unwrap();
        assert!(binding.enabled);

        let cursor = db
            .upsert_trigger_cursor(UpsertTriggerCursor {
                binding_id: binding.id.clone(),
                dedup_key: "pr:owner/repo#42@abc123".to_string(),
                state: TriggerCursorState::Fired,
                payload: Some(json!({"pr": 42})),
            })
            .unwrap();
        assert_eq!(cursor.state, TriggerCursorState::Fired);
        assert!(
            db.get_trigger_cursor(&binding.id, "pr:owner/repo#42@abc123")
                .unwrap()
                .is_some()
        );

        // Runs: one active (running), one paused in waiting_approval, plus a workflow PTY session
        db.create_session(NewSession {
            id: "wf-sess-1",
            project_id: &proj.id,
            profile_name: "pi",
            harness: HarnessKind::Pi,
            kind: SessionKind::Workflow,
            parent_session_id: None,
            title: "Workflow step worker",
            title_source: TitleSource::Auto,
            status: SessionStatus::Working,
            cwd: "/tmp/demo",
            native_session_id: None,
            transcript_path: None,
            git: GitSnapshot::default(),
            created_at: None,
            last_activity_at: None,
        })
        .unwrap();

        let running_run = db
            .create_workflow_run(NewWorkflowRun {
                id: "run-active".to_string(),
                binding_id: Some(binding.id.clone()),
                template_id: tpl.id.clone(),
                project_id: Some(proj.id.clone()),
                trigger_kind: WorkflowTriggerKind::GithubPr,
                trigger_summary: "PR #42".to_string(),
                trigger_payload: json!({"number": 42}),
                attachments: vec![],
                dry_run: false,
                status: WorkflowRunStatus::Running,
                graph_snapshot: tpl.graph_json.clone(),
            })
            .unwrap();
        let running_step = db
            .create_workflow_run_step(NewWorkflowRunStep {
                run_id: running_run.id.clone(),
                node_id: "agent_1".to_string(),
                node_kind: "agent".to_string(),
                attempt: 1,
                status: WorkflowStepStatus::Running,
                input: Some(json!({"pr": 42})),
                session_id: Some("wf-sess-1".to_string()),
            })
            .unwrap();

        let waiting_run = db
            .create_workflow_run(NewWorkflowRun {
                id: "run-waiting".to_string(),
                binding_id: Some(binding.id.clone()),
                template_id: tpl.id.clone(),
                project_id: Some(proj.id.clone()),
                trigger_kind: WorkflowTriggerKind::GithubPr,
                trigger_summary: "PR #43".to_string(),
                trigger_payload: json!({"number": 43}),
                attachments: vec![],
                dry_run: false,
                status: WorkflowRunStatus::WaitingApproval,
                graph_snapshot: tpl.graph_json.clone(),
            })
            .unwrap();
        let waiting_step = db
            .create_workflow_run_step(NewWorkflowRunStep {
                run_id: waiting_run.id.clone(),
                node_id: "act_lgtm".to_string(),
                node_kind: "action.github_pr".to_string(),
                attempt: 1,
                status: WorkflowStepStatus::WaitingApproval,
                input: Some(json!({"operation": "approve"})),
                session_id: None,
            })
            .unwrap();
        let approval = db
            .create_workflow_approval(NewWorkflowApproval {
                id: "appr-1".to_string(),
                run_id: waiting_run.id.clone(),
                step_id: waiting_step.id,
                node_id: "act_lgtm".to_string(),
                title: "Approve PR #43".to_string(),
                action_kind: "github_pr_approve".to_string(),
                preview: json!({"body": "LGTM"}),
            })
            .unwrap();

        let managed_run = db
            .create_workflow_run(NewWorkflowRun {
                id: "run-managed".to_string(),
                binding_id: Some(binding.id.clone()),
                template_id: tpl.id.clone(),
                project_id: Some(proj.id.clone()),
                trigger_kind: WorkflowTriggerKind::Action,
                trigger_summary: "Managed Research".to_string(),
                trigger_payload: json!({}),
                attachments: vec![],
                dry_run: false,
                status: WorkflowRunStatus::Running,
                graph_snapshot: tpl.graph_json.clone(),
            })
            .unwrap();
        let managed_step = db
            .create_workflow_run_step(NewWorkflowRunStep {
                run_id: managed_run.id.clone(),
                node_id: "agent_managed".to_string(),
                node_kind: "agent".to_string(),
                attempt: 1,
                status: WorkflowStepStatus::Running,
                input: Some(json!({"runner": "managed_agent"})),
                session_id: None,
            })
            .unwrap();
        assert!(
            db.update_workflow_run_step_trace(
                managed_step.id,
                &json!({
                    "runner": "managed_agent",
                    "managed_resumable": true,
                    "remote_id": "sess_01resumable"
                })
            )
            .unwrap()
        );

        // Simulate daemon restart reconciliation
        db.reconcile_on_startup().unwrap();

        // Active workflow session, running run, and running step reconcile to error/failed
        assert_eq!(
            db.get_session("wf-sess-1").unwrap().unwrap().status,
            SessionStatus::Error
        );
        let active_after = db.get_workflow_run(&running_run.id).unwrap().unwrap();
        assert_eq!(active_after.status, WorkflowRunStatus::Failed);
        assert!(active_after.finished_at.is_some());
        let step_after = db.get_workflow_run_step(running_step.id).unwrap().unwrap();
        assert_eq!(step_after.status, WorkflowStepStatus::Failed);

        // Managed async run + step with persisted remote_id survive restart intact for resume!
        let managed_after = db.get_workflow_run(&managed_run.id).unwrap().unwrap();
        assert_eq!(managed_after.status, WorkflowRunStatus::Running);
        assert!(managed_after.finished_at.is_none());
        let managed_step_after = db.get_workflow_run_step(managed_step.id).unwrap().unwrap();
        assert_eq!(managed_step_after.status, WorkflowStepStatus::Running);
        assert_eq!(
            managed_step_after.trace.unwrap()["remote_id"],
            "sess_01resumable"
        );

        // Waiting approval run, step, and pending approval survive restart intact!
        let waiting_after = db.get_workflow_run(&waiting_run.id).unwrap().unwrap();
        assert_eq!(waiting_after.status, WorkflowRunStatus::WaitingApproval);
        assert!(waiting_after.finished_at.is_none());
        let waiting_step_after = db.get_workflow_run_step(waiting_step.id).unwrap().unwrap();
        assert_eq!(waiting_step_after.status, WorkflowStepStatus::WaitingApproval);
        let appr_after = db.get_workflow_approval(&approval.id).unwrap().unwrap();
        assert_eq!(appr_after.status, WorkflowApprovalStatus::Pending);

        // Decide approval once; second attempt must fail
        let decided = db
            .decide_workflow_approval(
                &approval.id,
                DecideWorkflowApproval {
                    status: WorkflowApprovalStatus::Approved,
                    edited_payload: Some(json!({"body": "LGTM, clean diff!"})),
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(decided.status, WorkflowApprovalStatus::Approved);

        // Workflow node presets round-trip and reject raw secrets.
        let bad_preset = db.create_workflow_preset(NewWorkflowPreset {
            id: "pre-bad".into(),
            name: "Leaked".into(),
            description: String::new(),
            nodes: vec![json!({ "id": "n1", "config": { "token": "sk-ant-1234567890abcdef" } })],
            edges: vec![],
        });
        assert!(bad_preset.is_err());

        let preset = db
            .create_workflow_preset(NewWorkflowPreset {
                id: "pre-1".into(),
                name: "PR Review Pair".into(),
                description: "Agent + read tool".into(),
                nodes: vec![json!({ "id": "a1", "kind": "agent", "label": "Reviewer" })],
                edges: vec![],
            })
            .unwrap();
        assert_eq!(db.list_workflow_presets().unwrap().len(), 1);
        assert_eq!(db.list_workflow_presets().unwrap()[0].id, preset.id);
        assert!(db.delete_workflow_preset(&preset.id).unwrap());
        assert!(db.list_workflow_presets().unwrap().is_empty());
        assert!(decided.decided_at.is_some());
        assert!(
            db.decide_workflow_approval(
                &approval.id,
                DecideWorkflowApproval {
                    status: WorkflowApprovalStatus::Rejected,
                    edited_payload: None,
                },
            )
            .is_err()
        );
    }
}
