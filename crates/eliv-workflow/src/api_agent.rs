//! Bounded Direct API agent tool-calling loop with wired least-privilege built-in/custom tools,
//! skill/playbook injection, workspace context summaries, named Exit Port JSON Schema validation,
//! automatic schema-repair retries, and configurable turn/timeout/spend caps.

use crate::api_client::{
    ApiChatRequest, ApiClientConfig, ApiUsage, ChatMessage, DEFAULT_MAX_OUTPUT_TOKENS,
    DirectApiClient, ToolCallRequest, ToolResultMessage, ToolSpec, estimate_cost_cents,
    load_image_attachments,
};
use crate::engine::{StepContext, StepOutcome};
use crate::expr::render_template;
use crate::tools::{
    DEFAULT_MAX_CMD_OUTPUT_BYTES, WorkspaceToolScope, execute_builtin_tool_sync, fs_list_files,
    fs_read_file,
};
use eliv_core::workflows::{
    ApiBackendRecord, SecretScrubber, WorkflowToolKind, WorkflowToolRecord,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

const EMIT_OUTCOME_TOOL: &str = "emit_outcome";
const MAX_SCHEMA_REPAIR_RETRIES: u32 = 2;
const MAX_SKILL_FILE_BYTES: usize = 32 * 1024;
const MAX_TOOL_OUTPUT_CHARS: usize = 32 * 1024;
const DEFAULT_CUSTOM_TOOL_TIMEOUT_SECS: u64 = 30;

/// Callback allowing custom HTTP tools to expand `{{secret.NAME}}` placeholders while registering
/// resolved secret values into [`SecretScrubber`].
pub type SecretRenderer =
    Arc<dyn Fn(&str, &mut SecretScrubber) -> Result<String, String> + Send + Sync>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExitPortSpec {
    pub port: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub schema: Option<Value>,
}

/// Runtime environment supplied by `eliv-server` (or tests) to execute a `direct_api` agent step.
pub struct DirectApiAgentEnv {
    pub client: DirectApiClient,
    pub backend: ApiBackendRecord,
    pub api_key: Option<String>,
    pub workspace: Option<WorkspaceToolScope>,
    pub saved_tools: Vec<WorkflowToolRecord>,
    pub run_attachments: Vec<String>,
    /// Spend already accrued today across workflow runs (in cents) for spend-cap enforcement.
    pub spent_today_cents: i64,
    /// Optional secret placeholder renderer for custom HTTP tools.
    pub secret_renderer: Option<SecretRenderer>,
}

#[derive(Debug, Clone)]
enum RegisteredTool {
    Builtin { name: String },
    Custom(CustomToolSpec),
}

#[derive(Debug, Clone)]
struct CustomToolSpec {
    name: String,
    description: String,
    kind: WorkflowToolKind,
    read_only: bool,
    require_approval: bool,
    input_schema: Value,
    config: Value,
}

/// Runs a `direct_api` agent step to completion (or `WaitingApproval` / `Failed`).
pub async fn run_direct_api_agent(
    ctx: &StepContext,
    env: DirectApiAgentEnv,
    mut scrubber: SecretScrubber,
) -> StepOutcome {
    if let Some(ref key) = env.api_key {
        scrubber.add_secret(key.clone());
    }

    let model = ctx
        .inputs
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| env.backend.default_model.clone())
        .or_else(|| env.backend.models.first().cloned())
        .unwrap_or_default();
    if model.is_empty() {
        return StepOutcome::Failed {
            error: format!(
                "Agent '{}' has no model configured and backend '{}' has no default_model",
                ctx.node_id, env.backend.name
            ),
            trace: None,
        };
    }

    let exit_ports = parse_exit_ports(&ctx.inputs);
    let (tool_specs, tool_registry) = build_wired_tools(&ctx.wired_tools, &env.saved_tools, &exit_ports);

    let max_turns = ctx
        .inputs
        .get("max_turns")
        .and_then(Value::as_u64)
        .map(|v| v as u32)
        .unwrap_or(ctx.limits.max_turns);
    let timeout_secs = ctx
        .inputs
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .unwrap_or(ctx.limits.step_timeout_secs);

    let effective_spend_cap = resolve_spend_cap_cents(
        env.backend.daily_spend_cap_cents,
        ctx.limits.daily_spend_cap_cents,
    );

    let system_prompt = assemble_system_prompt(ctx, &env.workspace, &exit_ports).await;

    let mut image_paths = env.run_attachments.clone();
    if let Some(arr) = ctx.inputs.get("files").and_then(Value::as_array) {
        for item in arr {
            if let Some(p) = item.as_str()
                && !image_paths.iter().any(|existing| existing == p)
            {
                image_paths.push(p.to_string());
            }
        }
    }
    let images = tokio::task::spawn_blocking(move || load_image_attachments(&image_paths))
        .await
        .unwrap_or_default();

    let user_prompt = build_initial_user_prompt(ctx, images.len());
    let loop_fut = run_bounded_loop(
        ctx,
        &env,
        &model,
        system_prompt,
        user_prompt,
        images,
        exit_ports,
        tool_specs,
        tool_registry,
        max_turns,
        effective_spend_cap,
        &mut scrubber,
    );

    if timeout_secs > 0 {
        match tokio::time::timeout(Duration::from_secs(timeout_secs), loop_fut).await {
            Ok(outcome) => outcome,
            Err(_) => StepOutcome::Failed {
                error: format!("Agent '{}' timed out after {timeout_secs}s", ctx.node_id),
                trace: Some(json!({ "timed_out": true, "timeout_secs": timeout_secs })),
            },
        }
    } else {
        loop_fut.await
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_bounded_loop(
    ctx: &StepContext,
    env: &DirectApiAgentEnv,
    model: &str,
    system_prompt: String,
    user_prompt: String,
    images: Vec<crate::api_client::AttachmentImage>,
    exit_ports: Vec<ExitPortSpec>,
    tool_specs: Vec<ToolSpec>,
    tool_registry: BTreeMap<String, RegisteredTool>,
    max_turns: u32,
    spend_cap_cents: i64,
    scrubber: &mut SecretScrubber,
) -> StepOutcome {
    let client_cfg = ApiClientConfig {
        kind: env.backend.kind,
        base_url: env.backend.base_url.clone(),
        api_key: env.api_key.clone(),
        timeout_secs: ctx.limits.step_timeout_secs,
        provider_config: env.backend.provider_config.clone(),
    };

    let mut messages = vec![ChatMessage::User {
        text: user_prompt,
        images,
    }];
    let mut total_usage = ApiUsage::default();
    let mut turns_used: u32 = 0;
    let mut repair_retries: u32 = 0;
    let mut trace_turns: Vec<Value> = Vec::new();
    let mut force_emit_next = false;

    loop {
        if max_turns > 0 && turns_used >= max_turns {
            return StepOutcome::Failed {
                error: format!(
                    "Agent '{}' reached max_turns limit ({max_turns}) without emitting an outcome",
                    ctx.node_id
                ),
                trace: Some(scrubber.scrub_json(&json!({
                    "backend": env.backend.name,
                    "model": model,
                    "turns": trace_turns
                }))),
            };
        }

        let current_cost = estimate_cost_cents(
            env.backend.kind,
            model,
            total_usage,
            &env.backend.pricing,
        );
        if spend_cap_cents > 0 && env.spent_today_cents + current_cost >= spend_cap_cents {
            return StepOutcome::Failed {
                error: format!(
                    "Daily spend cap ({spend_cap_cents} cents) exceeded before turn {}",
                    turns_used + 1
                ),
                trace: Some(scrubber.scrub_json(&json!({
                    "backend": env.backend.name,
                    "model": model,
                    "spent_today_cents": env.spent_today_cents,
                    "run_est_cost_cents": current_cost,
                    "spend_cap_cents": spend_cap_cents,
                    "turns": trace_turns
                }))),
            };
        }

        turns_used += 1;
        let req = ApiChatRequest {
            model: model.to_string(),
            system_prompt: system_prompt.clone(),
            messages: messages.clone(),
            tools: tool_specs.clone(),
            force_tool_name: force_emit_next.then(|| EMIT_OUTCOME_TOOL.to_string()),
            max_tokens: DEFAULT_MAX_OUTPUT_TOKENS,
        };
        force_emit_next = false;

        let resp = match env.client.chat(&client_cfg, &req, scrubber).await {
            Ok(r) => r,
            Err(err) => {
                return StepOutcome::Failed {
                    error: scrubber.scrub_str(&err.to_string()),
                    trace: Some(scrubber.scrub_json(&json!({
                        "backend": env.backend.name,
                        "model": model,
                        "turns": trace_turns
                    }))),
                };
            }
        };
        total_usage.add(resp.usage);

        let tool_names: Vec<String> = resp.tool_calls.iter().map(|t| t.name.clone()).collect();
        trace_turns.push(json!({
            "turn": turns_used,
            "tool_calls": tool_names,
            "input_tokens": resp.usage.input_tokens,
            "output_tokens": resp.usage.output_tokens,
            "stop_reason": resp.stop_reason,
        }));

        messages.push(ChatMessage::Assistant {
            text: resp.text.clone(),
            tool_calls: resp.tool_calls.clone(),
        });

        // Case 1: Model finished without calling any tool — try parsing direct JSON outcome or request `emit_outcome`.
        if resp.tool_calls.is_empty() {
            if let Some((port, payload)) = try_parse_direct_outcome(&resp.text, &exit_ports) {
                let est_cost = estimate_cost_cents(
                    env.backend.kind,
                    model,
                    total_usage,
                    &env.backend.pricing,
                );
                return build_completed_outcome(
                    &port,
                    payload,
                    &resp.text,
                    env,
                    model,
                    turns_used,
                    total_usage,
                    est_cost,
                    trace_turns,
                    scrubber,
                );
            }
            if repair_retries < MAX_SCHEMA_REPAIR_RETRIES {
                repair_retries += 1;
                force_emit_next = true;
                messages.push(ChatMessage::User {
                    text: format!(
                        "You must finish by calling `{EMIT_OUTCOME_TOOL}` with one of these valid ports: {}.",
                        exit_ports
                            .iter()
                            .map(|p| p.port.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    images: vec![],
                });
                continue;
            }
            return StepOutcome::Failed {
                error: format!(
                    "Agent '{}' finished without calling `{EMIT_OUTCOME_TOOL}` after {repair_retries} repair attempt(s)",
                    ctx.node_id
                ),
                trace: Some(scrubber.scrub_json(&json!({
                    "backend": env.backend.name,
                    "model": model,
                    "last_text": resp.text.chars().take(500).collect::<String>(),
                    "turns": trace_turns
                }))),
            };
        }

        // Case 2: Process requested tool calls
        for call in &resp.tool_calls {
            if call.name == EMIT_OUTCOME_TOOL {
                match validate_emit_outcome(&call.arguments, &exit_ports) {
                    Ok((port, payload)) => {
                        let est_cost = estimate_cost_cents(
                            env.backend.kind,
                            model,
                            total_usage,
                            &env.backend.pricing,
                        );
                        return build_completed_outcome(
                            &port,
                            payload,
                            &resp.text,
                            env,
                            model,
                            turns_used,
                            total_usage,
                            est_cost,
                            trace_turns,
                            scrubber,
                        );
                    }
                    Err(validation_err) => {
                        if repair_retries >= MAX_SCHEMA_REPAIR_RETRIES {
                            return StepOutcome::Failed {
                                error: format!(
                                    "Agent '{}' emitted invalid outcome after {repair_retries} schema-repair retries: {validation_err}",
                                    ctx.node_id
                                ),
                                trace: Some(scrubber.scrub_json(&json!({
                                    "backend": env.backend.name,
                                    "model": model,
                                    "validation_error": validation_err,
                                    "turns": trace_turns
                                }))),
                            };
                        }
                        repair_retries += 1;
                        force_emit_next = true;
                        messages.push(ChatMessage::ToolResult(ToolResultMessage {
                            call_id: call.id.clone(),
                            name: call.name.clone(),
                            content: format!(
                                "Schema validation error: {validation_err}. Please call `{EMIT_OUTCOME_TOOL}` again with a valid port and payload."
                            ),
                            is_error: true,
                        }));
                        continue;
                    }
                }
            }

            // Execute wired built-in or custom tool
            match execute_registered_tool(call, &tool_registry, env, scrubber).await {
                ToolExecResult::Output { content, is_error } => {
                    messages.push(ChatMessage::ToolResult(ToolResultMessage {
                        call_id: call.id.clone(),
                        name: call.name.clone(),
                        content: scrubber.scrub_str(&truncate_chars(&content, MAX_TOOL_OUTPUT_CHARS)),
                        is_error,
                    }));
                }
                ToolExecResult::NeedsApproval { title, preview } => {
                    return StepOutcome::WaitingApproval {
                        title,
                        action_kind: "custom_tool".to_string(),
                        preview: scrubber.scrub_json(&preview),
                    };
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_completed_outcome(
    port: &str,
    payload: Value,
    assistant_text: &str,
    env: &DirectApiAgentEnv,
    model: &str,
    turns_used: u32,
    usage: ApiUsage,
    est_cost_cents: i64,
    trace_turns: Vec<Value>,
    scrubber: &SecretScrubber,
) -> StepOutcome {
    let clean_payload = scrubber.scrub_json(&payload);
    let summary = clean_payload
        .get("summary")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| scrubber.scrub_str(assistant_text));
    let mut out = Map::new();
    out.insert(port.to_string(), clean_payload.clone());
    out.insert("result".to_string(), clean_payload);
    out.insert("text".to_string(), Value::String(summary));
    StepOutcome::Completed {
        selected_ports: vec![port.to_string()],
        output: Value::Object(out),
        trace: Some(scrubber.scrub_json(&json!({
            "backend": env.backend.name,
            "model": model,
            "selected_port": port,
            "turns": trace_turns
        }))),
        turns_used: i64::from(turns_used),
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        est_cost_cents,
        session_id: None,
    }
}

// ---------------------------------------------------------------------------
// Tool registration & execution (built-in + custom)
// ---------------------------------------------------------------------------

enum ToolExecResult {
    Output { content: String, is_error: bool },
    NeedsApproval { title: String, preview: Value },
}

async fn execute_registered_tool(
    call: &ToolCallRequest,
    registry: &BTreeMap<String, RegisteredTool>,
    env: &DirectApiAgentEnv,
    scrubber: &mut SecretScrubber,
) -> ToolExecResult {
    let Some(entry) = registry.get(&call.name) else {
        return ToolExecResult::Output {
            content: format!(
                "Tool '{}' is not wired into this agent (least-privilege restriction)",
                call.name
            ),
            is_error: true,
        };
    };

    match entry {
        RegisteredTool::Builtin { name } => {
            let Some(scope) = env.workspace.clone() else {
                return ToolExecResult::Output {
                    content: format!("Built-in workspace tool '{name}' requires a bound project workspace"),
                    is_error: true,
                };
            };
            let tool_name = name.clone();
            let args = call.arguments.clone();
            match tokio::task::spawn_blocking(move || {
                execute_builtin_tool_sync(&scope, &tool_name, &args)
            })
            .await
            {
                Ok(Ok(val)) => ToolExecResult::Output {
                    content: serde_json::to_string(&val).unwrap_or_else(|_| "{}".to_string()),
                    is_error: false,
                },
                Ok(Err(err)) => ToolExecResult::Output {
                    content: format!("Tool error: {err}"),
                    is_error: true,
                },
                Err(join_err) => ToolExecResult::Output {
                    content: format!("Tool execution panicked: {join_err}"),
                    is_error: true,
                },
            }
        }
        RegisteredTool::Custom(spec) => {
            if !spec.read_only && spec.require_approval {
                return ToolExecResult::NeedsApproval {
                    title: format!("Approve custom tool '{}'", spec.name),
                    preview: json!({
                        "tool": spec.name,
                        "kind": spec.kind.as_str(),
                        "arguments": call.arguments,
                    }),
                };
            }
            execute_custom_tool(spec, &call.arguments, env, scrubber).await
        }
    }
}

async fn execute_custom_tool(
    spec: &CustomToolSpec,
    args: &Value,
    env: &DirectApiAgentEnv,
    scrubber: &mut SecretScrubber,
) -> ToolExecResult {
    let max_bytes = spec
        .config
        .get("max_output_bytes")
        .and_then(Value::as_u64)
        .map(|v| (v as usize).clamp(1024, DEFAULT_MAX_CMD_OUTPUT_BYTES))
        .unwrap_or(64 * 1024);
    let timeout_secs = spec
        .config
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_CUSTOM_TOOL_TIMEOUT_SECS)
        .clamp(1, 300);

    match spec.kind {
        WorkflowToolKind::Command => {
            let Some(program) = spec
                .config
                .get("program")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
            else {
                return ToolExecResult::Output {
                    content: format!(
                        "Custom command tool '{}' requires config.program",
                        spec.name
                    ),
                    is_error: true,
                };
            };
            let arg_templates: Vec<String> = spec
                .config
                .get("args")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(|tpl| render_template(tpl, args))
                        .collect()
                })
                .unwrap_or_default();
            let cwd = env
                .workspace
                .as_ref()
                .map(|w| w.canonical_root.clone())
                .unwrap_or_else(std::env::temp_dir);
            let run = tokio::time::timeout(
                Duration::from_secs(timeout_secs),
                tokio::task::spawn_blocking(move || {
                    run_custom_command(&program, &arg_templates, &cwd, max_bytes)
                }),
            )
            .await;
            match run {
                Ok(Ok(Ok(out))) => ToolExecResult::Output { content: out, is_error: false },
                Ok(Ok(Err(err))) => ToolExecResult::Output { content: err, is_error: true },
                Ok(Err(e)) => ToolExecResult::Output {
                    content: format!("Custom tool join error: {e}"),
                    is_error: true,
                },
                Err(_) => ToolExecResult::Output {
                    content: format!("Custom tool '{}' timed out after {timeout_secs}s", spec.name),
                    is_error: true,
                },
            }
        }
        WorkflowToolKind::Http => {
            let method = spec
                .config
                .get("method")
                .and_then(Value::as_str)
                .unwrap_or("GET")
                .to_ascii_uppercase();
            let raw_url = spec
                .config
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or("");
            let rendered_url = render_template(raw_url, args);
            let final_url = match resolve_secret_text(&rendered_url, &env.secret_renderer, scrubber) {
                Ok(u) => u,
                Err(e) => return ToolExecResult::Output { content: e, is_error: true },
            };
            if !(final_url.starts_with("http://") || final_url.starts_with("https://")) {
                return ToolExecResult::Output {
                    content: "Custom HTTP tool URL must start with http:// or https://".into(),
                    is_error: true,
                };
            }
            let Ok(http) = crate::api_client::build_http_client(timeout_secs) else {
                return ToolExecResult::Output {
                    content: "Failed to initialize HTTP client".into(),
                    is_error: true,
                };
            };
            let Ok(parsed_method) = reqwest::Method::from_bytes(method.as_bytes()) else {
                return ToolExecResult::Output {
                    content: format!("Invalid HTTP method '{method}'"),
                    is_error: true,
                };
            };
            let mut req = http.request(parsed_method, &final_url);
            if let Some(headers) = spec.config.get("headers").and_then(Value::as_object) {
                for (k, v) in headers {
                    if let Some(raw_val) = v.as_str() {
                        let rendered = render_template(raw_val, args);
                        match resolve_secret_text(&rendered, &env.secret_renderer, scrubber) {
                            Ok(val) => req = req.header(k.as_str(), val),
                            Err(e) => return ToolExecResult::Output { content: e, is_error: true },
                        }
                    }
                }
            }
            if method != "GET" && method != "HEAD" {
                req = req.json(args);
            }
            match req.send().await {
                Ok(resp) => {
                    let status = resp.status();
                    let bytes = resp.bytes().await.unwrap_or_default();
                    let slice = &bytes[..bytes.len().min(max_bytes)];
                    let text = String::from_utf8_lossy(slice).into_owned();
                    ToolExecResult::Output {
                        content: format!("HTTP {}: {}", status.as_u16(), scrubber.scrub_str(&text)),
                        is_error: !status.is_success(),
                    }
                }
                Err(err) => ToolExecResult::Output {
                    content: scrubber.scrub_str(&format!("HTTP tool failed: {err}")),
                    is_error: true,
                },
            }
        }
    }
}

fn resolve_secret_text(
    text: &str,
    renderer: &Option<SecretRenderer>,
    scrubber: &mut SecretScrubber,
) -> Result<String, String> {
    if !text.contains("{{secret.") {
        return Ok(text.to_string());
    }
    match renderer {
        Some(f) => f(text, scrubber),
        None => Err("Secret placeholders require a configured SecretRenderer".to_string()),
    }
}

fn run_custom_command(
    program: &str,
    args: &[String],
    cwd: &std::path::Path,
    cap: usize,
) -> Result<String, String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("Failed to spawn '{program}': {e}"))?;
    let mut out_buf = Vec::new();
    if let Some(mut stdout) = child.stdout.take() {
        let mut handle = stdout.by_ref().take((cap + 1) as u64);
        let _ = handle.read_to_end(&mut out_buf);
    }
    let mut err_buf = Vec::new();
    if let Some(mut stderr) = child.stderr.take() {
        let mut handle = stderr.by_ref().take(16 * 1024);
        let _ = handle.read_to_end(&mut err_buf);
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let truncated = out_buf.len() > cap;
    if truncated {
        out_buf.truncate(cap);
    }
    let mut text = String::from_utf8_lossy(&out_buf).into_owned();
    if truncated {
        text.push_str("\n... [truncated]");
    }
    if status.success() {
        Ok(text)
    } else {
        Err(format!(
            "Command exited with {}: {}",
            status.code().unwrap_or(-1),
            String::from_utf8_lossy(&err_buf).trim()
        ))
    }
}

fn build_wired_tools(
    wired: &[Value],
    saved_tools: &[WorkflowToolRecord],
    exit_ports: &[ExitPortSpec],
) -> (Vec<ToolSpec>, BTreeMap<String, RegisteredTool>) {
    let mut specs = Vec::new();
    let mut reg = BTreeMap::new();
    let mut seen = BTreeSet::new();

    for node in wired {
        let kind = node.get("kind").and_then(Value::as_str).unwrap_or("");
        let cfg = node.get("config").unwrap_or(&Value::Null);
        match kind {
            "eliv.workspace.files" | "git.read" | "github.pr.read" | "tool.builtin" => {
                let builtin_id = match kind {
                    "eliv.workspace.files" => "fs.workspace",
                    "git.read" => "git.read",
                    "github.pr.read" => "gh.pr.read",
                    _ => cfg.get("tool").and_then(Value::as_str).unwrap_or(""),
                };
                for spec in builtin_tool_specs(builtin_id) {
                    if seen.insert(spec.name.clone()) {
                        reg.insert(
                            spec.name.clone(),
                            RegisteredTool::Builtin { name: spec.name.clone() },
                        );
                        specs.push(spec);
                    }
                }
            }
            "tool.custom" => {
                if let Some(custom) = resolve_custom_tool_spec(cfg, saved_tools)
                    && seen.insert(custom.name.clone())
                {
                    specs.push(ToolSpec {
                        name: custom.name.clone(),
                        description: custom.description.clone(),
                        input_schema: custom.input_schema.clone(),
                    });
                    reg.insert(custom.name.clone(), RegisteredTool::Custom(custom));
                }
            }
            _ => {}
        }
    }

    specs.push(build_emit_outcome_tool_spec(exit_ports));
    (specs, reg)
}

fn resolve_custom_tool_spec(
    cfg: &Value,
    saved_tools: &[WorkflowToolRecord],
) -> Option<CustomToolSpec> {
    let name = cfg
        .get("tool_name")
        .or_else(|| cfg.get("name"))
        .and_then(Value::as_str)?
        .trim();
    if name.is_empty() || name == EMIT_OUTCOME_TOOL {
        return None;
    }
    if let Some(saved) = saved_tools.iter().find(|t| t.name == name) {
        let schema = saved
            .config
            .get("input_schema")
            .cloned()
            .unwrap_or_else(|| json!({"type": "object"}));
        let require_approval = cfg
            .get("require_approval")
            .and_then(Value::as_bool)
            .unwrap_or(!saved.read_only);
        return Some(CustomToolSpec {
            name: saved.name.clone(),
            description: saved.description.clone(),
            kind: saved.kind,
            read_only: saved.read_only,
            require_approval,
            input_schema: schema,
            config: saved.config.clone(),
        });
    }
    let kind = cfg
        .get("kind")
        .and_then(Value::as_str)
        .and_then(WorkflowToolKind::parse)
        .unwrap_or(WorkflowToolKind::Command);
    let read_only = cfg.get("read_only").and_then(Value::as_bool).unwrap_or(true);
    let require_approval = cfg
        .get("require_approval")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    Some(CustomToolSpec {
        name: name.to_string(),
        description: cfg
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("Custom workflow tool")
            .to_string(),
        kind,
        read_only,
        require_approval,
        input_schema: cfg
            .get("input_schema")
            .cloned()
            .unwrap_or_else(|| json!({"type": "object"})),
        config: cfg.clone(),
    })
}

fn builtin_tool_specs(builtin_id: &str) -> Vec<ToolSpec> {
    match builtin_id {
        "fs.workspace" => vec![
            ToolSpec {
                name: "read_file".into(),
                description: "Read a file inside the bound workspace (read-only, line-bounded).".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Workspace-relative file path" },
                        "start_line": { "type": "integer" },
                        "end_line": { "type": "integer" }
                    },
                    "required": ["path"]
                }),
            },
            ToolSpec {
                name: "list_files".into(),
                description: "List files in the bound workspace matching an optional glob.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "glob": { "type": "string" },
                        "max_entries": { "type": "integer" }
                    }
                }),
            },
            ToolSpec {
                name: "grep".into(),
                description: "Search for a literal substring across workspace files.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "pattern": { "type": "string" },
                        "glob": { "type": "string" },
                        "max_matches": { "type": "integer" }
                    },
                    "required": ["pattern"]
                }),
            },
        ],
        "git.read" => vec![
            ToolSpec {
                name: "git_status".into(),
                description: "Read lock-free git status (`--no-optional-locks`).".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": { "repo": { "type": "string" } }
                }),
            },
            ToolSpec {
                name: "git_diff".into(),
                description: "Read lock-free git diff.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "repo": { "type": "string" },
                        "base": { "type": "string" },
                        "head": { "type": "string" }
                    }
                }),
            },
            ToolSpec {
                name: "git_log".into(),
                description: "Read recent commits (`git log --oneline`).".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "repo": { "type": "string" },
                        "limit": { "type": "integer" }
                    }
                }),
            },
            ToolSpec {
                name: "git_show".into(),
                description: "Read a file or commit at a git revision (`rev:path`).".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "repo": { "type": "string" },
                        "rev_path": { "type": "string" }
                    },
                    "required": ["rev_path"]
                }),
            },
        ],
        "gh.pr.read" => vec![
            ToolSpec {
                name: "pr_metadata".into(),
                description: "Fetch GitHub PR metadata and changed file list via `gh`.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "repo": { "type": "string" },
                        "number": { "type": "integer" }
                    },
                    "required": ["repo", "number"]
                }),
            },
            ToolSpec {
                name: "pr_diff".into(),
                description: "Fetch GitHub PR unified diff without checking out the branch.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "repo": { "type": "string" },
                        "number": { "type": "integer" }
                    },
                    "required": ["repo", "number"]
                }),
            },
            ToolSpec {
                name: "pr_comments".into(),
                description: "Fetch GitHub PR comments and existing reviews.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "repo": { "type": "string" },
                        "number": { "type": "integer" }
                    },
                    "required": ["repo", "number"]
                }),
            },
        ],
        _ => vec![],
    }
}

fn build_emit_outcome_tool_spec(exit_ports: &[ExitPortSpec]) -> ToolSpec {
    let port_names: Vec<Value> = exit_ports.iter().map(|p| json!(p.port)).collect();
    let port_docs = exit_ports
        .iter()
        .map(|p| {
            let desc = if p.description.is_empty() {
                p.label.as_str()
            } else {
                p.description.as_str()
            };
            format!("'{}' ({})", p.port, desc)
        })
        .collect::<Vec<_>>()
        .join("; ");
    ToolSpec {
        name: EMIT_OUTCOME_TOOL.to_string(),
        description: format!(
            "Finish this agent step by routing to one declared Exit Port with its structured JSON payload. Ports: {port_docs}."
        ),
        input_schema: json!({
            "type": "object",
            "properties": {
                "port": {
                    "type": "string",
                    "enum": port_names,
                    "description": "The declared Exit Port to activate."
                },
                "payload": {
                    "type": "object",
                    "description": "Structured JSON payload matching the selected Exit Port's schema."
                }
            },
            "required": ["port", "payload"]
        }),
    }
}

// ---------------------------------------------------------------------------
// Prompt assembly & exit-port JSON Schema validation
// ---------------------------------------------------------------------------

pub(crate) async fn assemble_system_prompt(
    ctx: &StepContext,
    workspace: &Option<WorkspaceToolScope>,
    exit_ports: &[ExitPortSpec],
) -> String {
    let mut sections = Vec::new();
    let instructions = ctx
        .inputs
        .get("instructions")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if !instructions.is_empty() {
        sections.push(instructions.to_string());
    } else {
        sections.push(format!("You are workflow agent '{}'.", ctx.label));
    }

    // Inject wired skill/playbook cards
    let mut skill_blocks = Vec::new();
    for skill in &ctx.wired_skills {
        let label = skill
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or("Skill");
        let cfg = skill.get("config").unwrap_or(&Value::Null);
        let inline_body = cfg
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if !inline_body.is_empty() {
            skill_blocks.push(format!("### {label}\n{inline_body}"));
        }
        if let Some(rel_path) = cfg
            .get("file_path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && let Some(scope) = workspace.clone()
        {
            let path_owned = rel_path.to_string();
            let scoped = scope.with_max_file_bytes(MAX_SKILL_FILE_BYTES);
            if let Ok(Ok(read)) =
                tokio::task::spawn_blocking(move || fs_read_file(&scoped, &path_owned, None, None))
                    .await
            {
                skill_blocks.push(format!("### {label} ({rel_path})\n{}", read.content));
            }
        }
    }
    if !skill_blocks.is_empty() {
        sections.push(format!("## Attached Skills & Playbooks\n\n{}", skill_blocks.join("\n\n")));
    }

    // Workspace context summary when context_mode == "workspace"
    let context_mode = ctx
        .inputs
        .get("context_mode")
        .and_then(Value::as_str)
        .unwrap_or("workspace");
    if context_mode == "workspace"
        && let Some(scope) = workspace.clone()
    {
        let layout_str = scope.layout.as_str().to_string();
        let files = tokio::task::spawn_blocking(move || fs_list_files(&scope, None, Some(40)))
            .await
            .ok()
            .and_then(Result::ok)
            .map(|res| res.files)
            .unwrap_or_default();
        let preview = if files.is_empty() {
            "(empty workspace)".to_string()
        } else {
            files.join("\n")
        };
        sections.push(format!(
            "## Workspace Context\nLayout: `{layout_str}`\nSample files:\n```\n{preview}\n```"
        ));
    }

    // Exit port contract
    let mut port_lines = Vec::new();
    for p in exit_ports {
        let mut line = format!("- `{}`", p.port);
        if !p.description.is_empty() {
            line.push_str(&format!(": {}", p.description));
        }
        if let Some(ref schema) = p.schema {
            line.push_str(&format!(" — schema: `{}`", schema));
        }
        port_lines.push(line);
    }
    sections.push(format!(
        "## Completion Contract\nWhen you have completed your task, call `{EMIT_OUTCOME_TOOL}` with one of these declared Exit Ports and a matching JSON payload:\n{}",
        port_lines.join("\n")
    ));

    sections.join("\n\n")
}

fn build_initial_user_prompt(ctx: &StepContext, image_count: usize) -> String {
    let payload_str = serde_json::to_string_pretty(&ctx.trigger_payload)
        .unwrap_or_else(|_| "{}".to_string());
    let truncated_payload = truncate_chars(&payload_str, 12_000);
    let mut out = format!("Trigger payload:\n```json\n{truncated_payload}\n```");
    if image_count > 0 {
        out.push_str(&format!(
            "\n\n({image_count} image attachment(s) are included in this message.)"
        ));
    }
    out.push_str(&format!(
        "\n\nUse your wired tools if needed, then call `{EMIT_OUTCOME_TOOL}` to complete this step."
    ));
    out
}

pub fn parse_exit_ports(inputs: &Value) -> Vec<ExitPortSpec> {
    let mut ports = Vec::new();
    if let Some(arr) = inputs.get("outputs").and_then(Value::as_array) {
        for item in arr {
            if let Some(port) = item.get("port").and_then(Value::as_str).map(str::trim)
                && !port.is_empty()
            {
                ports.push(ExitPortSpec {
                    port: port.to_string(),
                    label: item
                        .get("label")
                        .and_then(Value::as_str)
                        .unwrap_or(port)
                        .to_string(),
                    description: item
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    schema: item.get("schema").cloned(),
                });
            }
        }
    }
    if ports.is_empty() {
        ports.push(ExitPortSpec {
            port: "done".to_string(),
            label: "Done".to_string(),
            description: "Default completion exit port".to_string(),
            schema: None,
        });
    }
    ports
}

fn validate_emit_outcome(
    args: &Value,
    exit_ports: &[ExitPortSpec],
) -> Result<(String, Value), String> {
    let port = args
        .get("port")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Missing required string field 'port'".to_string())?;
    let spec = exit_ports.iter().find(|p| p.port == port).ok_or_else(|| {
        format!(
            "Unknown exit port '{port}'; allowed ports: {}",
            exit_ports
                .iter()
                .map(|p| p.port.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
    })?;
    let payload = args.get("payload").cloned().unwrap_or_else(|| json!({}));
    if let Some(ref schema) = spec.schema {
        validate_json_schema(schema, &payload, "payload")?;
    }
    Ok((port.to_string(), payload))
}

fn try_parse_direct_outcome(text: &str, exit_ports: &[ExitPortSpec]) -> Option<(String, Value)> {
    let trimmed = text.trim();
    if let Ok(parsed) = serde_json::from_str::<Value>(trimmed)
        && let Ok(valid) = validate_emit_outcome(&parsed, exit_ports)
    {
        return Some(valid);
    }
    // Single exit port with no strict JSON schema: allow plain-text answer cleanly.
    if exit_ports.len() == 1 && exit_ports[0].schema.is_none() && !trimmed.is_empty() {
        return Some((exit_ports[0].port.clone(), json!({ "summary": trimmed })));
    }
    None
}

/// Validates a JSON value against the core JSON Schema subset (`type`, `required`, `properties`,
/// `items`, `enum`) used by workflow Exit Ports.
pub fn validate_json_schema(schema: &Value, value: &Value, path: &str) -> Result<(), String> {
    let Some(obj) = schema.as_object() else {
        return Ok(());
    };
    if let Some(expected_type) = obj.get("type").and_then(Value::as_str) {
        let matches = match expected_type {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "number" => value.is_number(),
            "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
            "boolean" => value.is_boolean(),
            "null" => value.is_null(),
            _ => true,
        };
        if !matches {
            return Err(format!("Expected {expected_type} at '{path}'"));
        }
    }
    if let Some(allowed) = obj.get("enum").and_then(Value::as_array)
        && !allowed.contains(value)
    {
        return Err(format!("Value at '{path}' is not in allowed enum set"));
    }
    if let Some(val_obj) = value.as_object() {
        if let Some(required) = obj.get("required").and_then(Value::as_array) {
            for req in required {
                if let Some(key) = req.as_str()
                    && !val_obj.contains_key(key)
                {
                    return Err(format!("Missing required field '{path}.{key}'"));
                }
            }
        }
        if let Some(props) = obj.get("properties").and_then(Value::as_object) {
            for (k, prop_schema) in props {
                if let Some(field_val) = val_obj.get(k) {
                    validate_json_schema(prop_schema, field_val, &format!("{path}.{k}"))?;
                }
            }
        }
    }
    if let Some(arr) = value.as_array()
        && let Some(item_schema) = obj.get("items")
    {
        for (i, item) in arr.iter().enumerate() {
            validate_json_schema(item_schema, item, &format!("{path}[{i}]"))?;
        }
    }
    Ok(())
}

pub(crate) fn resolve_spend_cap_cents(backend_cap: Option<i64>, limits_cap: u64) -> i64 {
    let b = backend_cap.unwrap_or(0).max(0);
    let l = i64::try_from(limits_cap).unwrap_or(0).max(0);
    match (b, l) {
        (0, 0) => 0,
        (x, 0) => x,
        (0, y) => y,
        (x, y) => x.min(y),
    }
}

pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}\n... [truncated]")
    } else {
        head
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api_client::ApiHttpTransport;
    use crate::engine::{BoxFuture, ExecutionLimits};
    use eliv_core::workflows::ApiBackendKind;
    use std::sync::atomic::{AtomicUsize, Ordering};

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

    fn test_backend(kind: ApiBackendKind, url: String, cap_cents: Option<i64>) -> ApiBackendRecord {
        ApiBackendRecord {
            id: "b1".into(),
            name: "mock-backend".into(),
            kind,
            base_url: Some(url),
            secret_ref: Some("{{secret.k}}".into()),
            default_model: Some("claude-sonnet-4-6".into()),
            models: vec!["claude-sonnet-4-6".into()],
            max_concurrent: 2,
            daily_spend_cap_cents: cap_cents,
            pricing: BTreeMap::new(),
            provider_config: BTreeMap::new(),
            created_at: 1,
            updated_at: 1,
        }
    }

    #[tokio::test]
    async fn bounded_tool_loop_reads_workspace_file_repairs_schema_and_emits_exit_port() {
        let ws = std::env::temp_dir().join(format!(
            "eliv-agent-loop-{}",
            ulid::Ulid::new().to_string().to_lowercase()
        ));
        std::fs::create_dir_all(ws.join("src")).unwrap();
        std::fs::write(ws.join("src/lib.rs"), "pub fn answer() -> u32 { 42 }\n").unwrap();

        let turn = Arc::new(AtomicUsize::new(0));
        let turn_clone = Arc::clone(&turn);
        let client = DirectApiClient::from_transport(mock_transport(
            move |_url, _headers, body| {
                let n = turn_clone.fetch_add(1, Ordering::SeqCst);
                let resp = match n {
                    // Turn 1: agent calls wired `read_file`
                    0 => json!({
                        "stop_reason": "tool_use",
                        "content": [{
                            "type": "tool_use",
                            "id": "tu_read",
                            "name": "read_file",
                            "input": { "path": "src/lib.rs" }
                        }],
                        "usage": { "input_tokens": 200, "output_tokens": 40 }
                    }),
                    // Turn 2: agent saw `42` in tool result, calls `emit_outcome` MISSING required `summary` -> triggers schema repair!
                    1 => {
                        let body_str = body.to_string();
                        assert!(body_str.contains("pub fn answer() -> u32 { 42 }"));
                        json!({
                            "stop_reason": "tool_use",
                            "content": [{
                                "type": "tool_use",
                                "id": "tu_bad",
                                "name": "emit_outcome",
                                "input": { "port": "lgtm", "payload": {} }
                            }],
                            "usage": { "input_tokens": 250, "output_tokens": 30 }
                        })
                    }
                    // Turn 3: agent repairs schema and emits valid `lgtm`
                    _ => {
                        assert!(body.to_string().contains("Missing required field 'payload.summary'"));
                        json!({
                            "stop_reason": "tool_use",
                            "content": [{
                                "type": "tool_use",
                                "id": "tu_ok",
                                "name": "emit_outcome",
                                "input": { "port": "lgtm", "payload": { "summary": "answer() returns 42 cleanly." } }
                            }],
                            "usage": { "input_tokens": 300, "output_tokens": 45 }
                        })
                    }
                };
                Ok((200, resp.to_string()))
            },
        ));

        let ctx = StepContext {
            run_id: "r1".into(),
            node_id: "agent_1".into(),
            node_kind: "agent".into(),
            label: "Reviewer".into(),
            step_id: None,
            previous_trace: None,
            inputs: json!({
                "instructions": "Verify answer() in src/lib.rs",
                "outputs": [{
                    "port": "lgtm",
                    "label": "LGTM",
                    "schema": {
                        "type": "object",
                        "properties": { "summary": { "type": "string" } },
                        "required": ["summary"]
                    }
                }]
            }),
            wired_tools: vec![json!({ "kind": "tool.builtin", "config": { "tool": "fs.workspace" } })],
            wired_skills: vec![json!({ "label": "Checklist", "config": { "body": "Verify return value." } })],
            trigger_payload: json!({ "number": 7 }),
            limits: ExecutionLimits::default(),
        };

        let env = DirectApiAgentEnv {
            client,
            backend: test_backend(ApiBackendKind::AnthropicMessages, "https://api.anthropic.com".into(), None),
            api_key: Some("sk-ant-mock-key-12345".into()),
            workspace: Some(WorkspaceToolScope::new(&ws).unwrap()),
            saved_tools: vec![],
            run_attachments: vec![],
            spent_today_cents: 0,
            secret_renderer: None,
        };

        let outcome = run_direct_api_agent(&ctx, env, SecretScrubber::new()).await;
        match outcome {
            StepOutcome::Completed {
                selected_ports,
                output,
                turns_used,
                input_tokens,
                output_tokens,
                est_cost_cents,
                ..
            } => {
                assert_eq!(selected_ports, vec!["lgtm"]);
                assert_eq!(output["lgtm"]["summary"], json!("answer() returns 42 cleanly."));
                assert_eq!(turns_used, 3);
                assert_eq!(input_tokens, 750);
                assert_eq!(output_tokens, 115);
                assert!(est_cost_cents >= 1);
            }
            other => panic!("expected Completed, got {other:?}"),
        }

        let _ = std::fs::remove_dir_all(&ws);
    }

    #[tokio::test]
    async fn spend_cap_blocks_llm_calls_and_mutating_custom_tool_pauses_for_approval() {
        let client = DirectApiClient::from_transport(mock_transport(|_, _, _| {
            Ok((
                200,
                json!({
                    "choices": [{
                        "finish_reason": "tool_calls",
                        "message": {
                            "role": "assistant",
                            "content": null,
                            "tool_calls": [{
                                "id": "tc_mut",
                                "type": "function",
                                "function": {
                                    "name": "deploy_hook",
                                    "arguments": "{\"env\":\"staging\"}"
                                }
                            }]
                        }
                    }],
                    "usage": { "prompt_tokens": 50, "completion_tokens": 20 }
                })
                .to_string(),
            ))
        }));

        let ctx = StepContext {
            run_id: "r2".into(),
            node_id: "agent_2".into(),
            node_kind: "agent".into(),
            label: "Ops".into(),
            step_id: None,
            previous_trace: None,
            inputs: json!({ "instructions": "Deploy" }),
            wired_tools: vec![json!({
                "kind": "tool.custom",
                "config": {
                    "tool_name": "deploy_hook",
                    "kind": "http",
                    "url": "https://example.invalid/deploy",
                    "read_only": false,
                    "require_approval": true
                }
            })],
            wired_skills: vec![],
            trigger_payload: json!({}),
            limits: ExecutionLimits::default(),
        };

        // 1. Spend cap already exceeded -> fails BEFORE making any HTTP call.
        let capped_env = DirectApiAgentEnv {
            client: client.clone(),
            backend: test_backend(ApiBackendKind::OpenaiCompatible, "http://127.0.0.1:8000".into(), Some(500)),
            api_key: None,
            workspace: None,
            saved_tools: vec![],
            run_attachments: vec![],
            spent_today_cents: 500,
            secret_renderer: None,
        };
        let capped = run_direct_api_agent(&ctx, capped_env, SecretScrubber::new()).await;
        assert!(matches!(capped, StepOutcome::Failed { ref error, .. } if error.contains("spend cap")));

        // 2. Uncapped run -> model calls mutating custom tool -> pauses cleanly in WaitingApproval!
        let uncapped_env = DirectApiAgentEnv {
            client,
            backend: test_backend(ApiBackendKind::OpenaiCompatible, "http://127.0.0.1:8000".into(), Some(0)),
            api_key: None,
            workspace: None,
            saved_tools: vec![],
            run_attachments: vec![],
            spent_today_cents: 9999,
            secret_renderer: None,
        };
        let paused = run_direct_api_agent(&ctx, uncapped_env, SecretScrubber::new()).await;
        assert!(matches!(
            paused,
            StepOutcome::WaitingApproval { ref action_kind, .. } if action_kind == "custom_tool"
        ));
    }
}
