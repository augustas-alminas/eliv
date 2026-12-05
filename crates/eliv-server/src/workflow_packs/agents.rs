//! Agents step pack: `agent` (`direct_api`, `local_pty`, and `managed_agent`).

use super::ServerStepPack;
use crate::workflow_runner::{StepRuntime, WorkflowPtyCompletion};
use eliv_core::config::{ProfileConfig, normalize_path};
use eliv_core::db::NewSession;
use eliv_core::git::GitSnapshot;
use eliv_core::types::{HarnessKind, SessionKind, SessionStatus, TitleSource, now_ms};
use eliv_core::workflows::{ApiBackendRecord, SecretScrubber};
use eliv_providers::SessionContext;
use eliv_workflow::tools::WorkspaceToolScope;
use eliv_workflow::{
    ApiProviderRegistry, BoxFuture, DirectApiAgentEnv, ExitPortSpec, ManagedAgentEnv,
    ManagedProgressCallback, SecretRenderer, StepContext, StepOutcome, parse_exit_ports,
    run_direct_api_agent, run_managed_agent, validate_json_schema,
};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

const MS_PER_DAY: i64 = 86_400_000;

pub(crate) struct AgentsStepPack;

impl ServerStepPack for AgentsStepPack {
    fn pack_id(&self) -> &'static str {
        "agents"
    }

    fn handles(&self, node_kind: &str) -> bool {
        node_kind == "agent"
    }

    fn execute<'a>(
        &'a self,
        runtime: &'a StepRuntime,
        ctx: &'a StepContext,
    ) -> BoxFuture<'a, StepOutcome> {
        Box::pin(async move {
            let runner_kind = ctx
                .inputs
                .get("runner")
                .and_then(Value::as_str)
                .unwrap_or("direct_api");
            match runner_kind {
                "direct_api" => run_direct_api_agent_step(runtime, ctx).await,
                "managed_agent" => run_managed_agent_step(runtime, ctx, None).await,
                "local_pty" => run_local_pty_agent_step(runtime, ctx).await,
                other => StepOutcome::Failed {
                    error: format!(
                        "Unknown agent runner '{other}' (expected 'direct_api', 'managed_agent', or 'local_pty')"
                    ),
                    trace: None,
                },
            }
        })
    }
}

async fn run_direct_api_agent_step(runtime: &StepRuntime, ctx: &StepContext) -> StepOutcome {
    let backend = match resolve_backend(runtime, ctx, false) {
        Ok(b) => b,
        Err(msg) => return StepOutcome::Failed { error: msg, trace: None },
    };

    // If the user selected a ManagedAsync backend on an agent node while leaving runner as
    // `direct_api`, route seamlessly to the managed async runner.
    let providers = ApiProviderRegistry::with_builtins();
    if providers
        .get(backend.kind)
        .is_some_and(|p| p.supports_managed_async())
    {
        return run_managed_agent_step(runtime, ctx, Some(backend)).await;
    }

    let (api_key, scrubber) = match resolve_backend_secret(runtime, &backend).await {
        Ok(pair) => pair,
        Err(err) => return StepOutcome::Failed { error: err, trace: None },
    };

    let _permit = runtime
        .coordinator
        .limiter()
        .acquire(&backend.id, backend.max_concurrent)
        .await;

    let client = match runtime.coordinator.direct_api_client() {
        Ok(c) => c,
        Err(err) => return StepOutcome::Failed { error: err, trace: None },
    };
    let workspace = match resolve_workspace_scope(runtime, ctx) {
        Ok(ws) => ws,
        Err(err) => return StepOutcome::Failed { error: err, trace: None },
    };
    let saved_tools = runtime.state.db.list_workflow_tools().unwrap_or_default();
    let day_start = start_of_utc_day_ms();
    let spent_today_cents = runtime
        .state
        .db
        .workflow_spend_cents_since(day_start)
        .unwrap_or(0);

    let secrets_for_tools = runtime.state.secrets.clone();
    let secret_renderer: SecretRenderer = Arc::new(move |tpl, sc| {
        secrets_for_tools
            .render_string_with_secrets(tpl, sc)
            .map_err(|e| e.to_string())
    });

    let env = DirectApiAgentEnv {
        client,
        backend,
        api_key,
        workspace,
        saved_tools,
        run_attachments: runtime.attachments.clone(),
        spent_today_cents,
        secret_renderer: Some(secret_renderer),
    };
    run_direct_api_agent(ctx, env, scrubber).await
}

async fn run_managed_agent_step(
    runtime: &StepRuntime,
    ctx: &StepContext,
    pre_resolved: Option<ApiBackendRecord>,
) -> StepOutcome {
    let backend = match pre_resolved {
        Some(b) => b,
        None => match resolve_backend(runtime, ctx, true) {
            Ok(b) => b,
            Err(msg) => return StepOutcome::Failed { error: msg, trace: None },
        },
    };

    let (api_key, scrubber) = match resolve_backend_secret(runtime, &backend).await {
        Ok(pair) => pair,
        Err(err) => return StepOutcome::Failed { error: err, trace: None },
    };

    let _permit = runtime
        .coordinator
        .limiter()
        .acquire(&backend.id, backend.max_concurrent)
        .await;

    let client = match runtime.coordinator.direct_api_client() {
        Ok(c) => c,
        Err(err) => return StepOutcome::Failed { error: err, trace: None },
    };
    let workspace = match resolve_workspace_scope(runtime, ctx) {
        Ok(ws) => ws,
        Err(err) => return StepOutcome::Failed { error: err, trace: None },
    };
    let day_start = start_of_utc_day_ms();
    let spent_today_cents = runtime
        .state
        .db
        .workflow_spend_cents_since(day_start)
        .unwrap_or(0);

    let on_progress: Option<ManagedProgressCallback> = ctx.step_id.map(|step_id| {
        let state = Arc::clone(&runtime.state);
        Arc::new(move |trace: &Value| {
            let _ = state.db.update_workflow_run_step_trace(step_id, trace);
        }) as ManagedProgressCallback
    });

    let env = ManagedAgentEnv {
        client,
        backend,
        api_key,
        workspace,
        run_attachments: runtime.attachments.clone(),
        spent_today_cents,
        on_progress,
        cancel_rx: runtime.cancel_rx.clone(),
        poll_interval_override: runtime.coordinator.managed_poll_interval_override(),
    };
    run_managed_agent(ctx, env, scrubber).await
}

pub(crate) async fn resolve_backend_secret(
    runtime: &StepRuntime,
    backend: &ApiBackendRecord,
) -> Result<(Option<String>, SecretScrubber), String> {
    let mut scrubber = SecretScrubber::new();
    let Some(secret_ref) = backend.secret_ref.clone() else {
        return Ok((None, scrubber));
    };
    let secrets = runtime.state.secrets.clone();
    let resolved = tokio::task::spawn_blocking(move || {
        let mut sc = SecretScrubber::new();
        secrets.resolve_ref(&secret_ref, &mut sc)
    })
    .await
    .map_err(|e| format!("Secret resolution task failed: {e}"))?
    .map_err(|err| format!("Failed to resolve backend credential: {err}"))?;
    scrubber.add_secret(resolved.clone());
    Ok((Some(resolved), scrubber))
}

async fn run_local_pty_agent_step(runtime: &StepRuntime, ctx: &StepContext) -> StepOutcome {
    let project = match runtime.resolve_project(ctx) {
        Ok(p) => p,
        Err(err) => return StepOutcome::Failed { error: err, trace: None },
    };
    let (profile_name, profile) = match resolve_local_pty_profile(runtime, ctx) {
        Ok(pair) => pair,
        Err(err) => return StepOutcome::Failed { error: err, trace: None },
    };

    let provider = eliv_providers::provider_for(profile.harness);
    if provider.launch_prompt_delivery() == eliv_providers::LaunchPromptDelivery::Argument {
        let program = eliv_providers::util::resolve_binary(&profile.binary);
        if eliv_providers::is_batch_shim(&program) {
            return StepOutcome::Failed {
                error: format!(
                    "Profile '{profile_name}' runs through a batch shim ({}), which cannot take a workflow prompt safely",
                    program.display()
                ),
                trace: None,
            };
        }
    }
    let project_launch = runtime.state.project_launch_of(&project);
    if let Err(err) = project_launch.check_shim(&profile, &format!("Profile '{profile_name}'")) {
        return StepOutcome::Failed { error: err, trace: None };
    }

    let exit_ports = parse_exit_ports(&ctx.inputs);
    let output_dir = runtime.state.data_dir.join("workflow-step-outputs");
    let _ = std::fs::create_dir_all(&output_dir);
    let output_file = output_dir.join(format!("{}-{}.json", ctx.run_id, ulid::Ulid::new()));

    let attachments = runtime.collect_attachments(ctx);
    let prompt = build_local_pty_prompt(ctx, &exit_ports, &attachments, &output_file);
    let session_id = ulid::Ulid::new().to_string();
    let cwd = match runtime.resolve_workspace_dir_override(ctx, "workspace_dir") {
        Ok(Some(dir)) => normalize_path(&dir),
        Ok(None) => normalize_path(Path::new(&project.root_path)),
        Err(err) => return StepOutcome::Failed { error: err, trace: None },
    };
    let title = format!("Workflow: {}", ctx.label);

    if let Err(err) = runtime.state.db.create_session(NewSession {
        id: &session_id,
        project_id: &project.id,
        profile_name: &profile_name,
        harness: profile.harness,
        kind: SessionKind::Workflow,
        parent_session_id: None,
        title: &title,
        title_source: TitleSource::Auto,
        status: SessionStatus::Starting,
        cwd: &cwd,
        native_session_id: None,
        transcript_path: None,
        git: GitSnapshot::default(),
        created_at: None,
        last_activity_at: None,
    }) {
        return StepOutcome::Failed {
            error: format!("Failed to create workflow worker session: {err}"),
            trace: None,
        };
    }

    let model_override = ctx
        .inputs
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let sess_ctx = SessionContext {
        session_id: &session_id,
        project_id: &project.id,
        profile_name: &profile_name,
        cwd: Path::new(&cwd),
        eliv_url: &runtime.state.eliv_url,
        data_dir: &runtime.state.data_dir,
        eliv_exe: runtime.state.eliv_exe.as_deref(),
        project_args: project_launch.args_for(profile.harness),
        project_env: &project_launch.env,
    };
    let mut spec = provider.build_delegate_spec(
        &profile,
        &sess_ctx,
        &prompt,
        model_override,
        None,
        1,
    );
    spec.env.insert(
        "ELIV_STEP_OUTPUT_PATH".to_string(),
        output_file.to_string_lossy().into_owned(),
    );
    if let Some(ref native_id) = spec.assigned_native_id {
        let _ = runtime
            .state
            .db
            .update_session_native(&session_id, Some(native_id), None);
    }

    let waiter = runtime.coordinator.register_pty_waiter(session_id.clone());
    if let Err(err) =
        runtime
            .state
            .spawn_session_pty(session_id.clone(), profile.harness, &spec, 120, 36)
    {
        runtime.coordinator.clear_pty_waiter(&session_id);
        let _ = runtime.state.db.update_session_status(
            &session_id,
            SessionStatus::Error,
            None,
            Some(&err.to_string()),
            false,
        );
        return StepOutcome::Failed {
            error: format!("Failed to spawn local_pty workflow worker: {err}"),
            trace: None,
        };
    }

    let timeout_secs = ctx
        .inputs
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .unwrap_or(ctx.limits.step_timeout_secs);

    let completion = if timeout_secs == 0 {
        waiter.await.ok()
    } else {
        match tokio::time::timeout(Duration::from_secs(timeout_secs), waiter).await {
            Ok(res) => res.ok(),
            Err(_) => {
                runtime.coordinator.clear_pty_waiter(&session_id);
                runtime.state.pty.kill(&session_id);
                let _ = std::fs::remove_file(&output_file);
                let _ = runtime.state.db.update_session_status(
                    &session_id,
                    SessionStatus::Error,
                    None,
                    Some("Workflow worker timed out"),
                    false,
                );
                return StepOutcome::Failed {
                    error: format!("local_pty worker timed out after {timeout_secs}s"),
                    trace: Some(json!({ "session_id": session_id })),
                };
            }
        }
    };

    runtime.state.pty.kill(&session_id);
    let _ = runtime.state.db.update_session_status(
        &session_id,
        SessionStatus::Settled,
        Some(0),
        None,
        false,
    );

    let file_content = std::fs::read_to_string(&output_file).ok();
    let _ = std::fs::remove_file(&output_file);

    let (reply_text, exit_err) = match completion {
        Some(WorkflowPtyCompletion::TurnEnded {
            last_assistant_message,
            error,
        }) => (last_assistant_message, error),
        Some(WorkflowPtyCompletion::ProcessExited { exit_code }) => {
            let err = (exit_code != 0 && file_content.is_none())
                .then(|| format!("local_pty worker exited with code {exit_code}"));
            let sess = runtime.state.db.get_session(&session_id).ok().flatten();
            let reply = if let Some(sess) = sess {
                let prof = runtime.state.profile_config(&sess.profile_name);
                tokio::task::spawn_blocking(move || {
                    eliv_providers::extract_last_assistant_reply(&sess, prof.as_ref())
                })
                .await
                .ok()
                .flatten()
            } else {
                None
            };
            (reply, err)
        }
        None => (
            None,
            Some("local_pty worker waiter dropped unexpectedly".to_string()),
        ),
    };

    if let Some(err) = exit_err
        && file_content.is_none()
    {
        return StepOutcome::Failed {
            error: err,
            trace: Some(json!({ "session_id": session_id })),
        };
    }

    let (port, payload, summary) =
        match parse_local_pty_outcome(file_content.as_deref(), reply_text.as_deref(), &exit_ports) {
            Ok(tuple) => tuple,
            Err(err) => {
                return StepOutcome::Failed {
                    error: err,
                    trace: Some(json!({ "session_id": session_id, "reply": reply_text })),
                };
            }
        };

    StepOutcome::Completed {
        selected_ports: vec![port.clone()],
        output: json!({
            "port": port,
            "result": payload,
            "text": summary,
        }),
        trace: Some(json!({
            "runner": "local_pty",
            "profile": profile_name,
            "session_id": session_id,
        })),
        turns_used: 1,
        input_tokens: 0,
        output_tokens: 0,
        est_cost_cents: 0,
        session_id: Some(session_id),
    }
}

fn resolve_backend(
    runtime: &StepRuntime,
    ctx: &StepContext,
    prefer_managed: bool,
) -> Result<ApiBackendRecord, String> {
    let requested = ctx
        .inputs
        .get("backend")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(name_or_id) = requested {
        if let Ok(Some(by_name)) = runtime.state.db.get_api_backend_by_name(name_or_id) {
            return Ok(by_name);
        }
        if let Ok(Some(by_id)) = runtime.state.db.get_api_backend(name_or_id) {
            return Ok(by_id);
        }
        return Err(format!("API backend '{name_or_id}' not found"));
    }
    let all = runtime
        .state
        .db
        .list_api_backends()
        .map_err(|e| e.to_string())?;
    if prefer_managed {
        let providers = ApiProviderRegistry::with_builtins();
        let managed: Vec<ApiBackendRecord> = all
            .iter()
            .filter(|b| {
                providers
                    .get(b.kind)
                    .is_some_and(|p| p.supports_managed_async())
            })
            .cloned()
            .collect();
        if managed.len() == 1 {
            return Ok(managed.into_iter().next().expect("len == 1"));
        }
    }
    if all.len() == 1 {
        return Ok(all.into_iter().next().expect("len == 1"));
    }
    Err(if prefer_managed {
        "Managed agent node must specify a configured managed cloud backend name".to_string()
    } else {
        "Agent node must specify a configured API backend name".to_string()
    })
}

fn resolve_workspace_scope(
    runtime: &StepRuntime,
    ctx: &StepContext,
) -> Result<Option<WorkspaceToolScope>, String> {
    if let Some(dir) = runtime.resolve_workspace_dir_override(ctx, "workspace_dir")? {
        return WorkspaceToolScope::new(&dir)
            .map(Some)
            .map_err(|e| e.to_string());
    }
    let Some(pid) = runtime.project_id.as_deref() else {
        return Ok(None);
    };
    let Some(proj) = runtime.state.db.get_project(pid).ok().flatten() else {
        return Ok(None);
    };
    Ok(WorkspaceToolScope::new(Path::new(&proj.root_path)).ok())
}

fn resolve_local_pty_profile(
    runtime: &StepRuntime,
    ctx: &StepContext,
) -> Result<(String, ProfileConfig), String> {
    let profiles = runtime.state.profiles_map();
    let req_profile = ctx
        .inputs
        .get("profile")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let (name, profile) = if let Some(pname) = req_profile {
        let p = profiles
            .get(pname)
            .cloned()
            .ok_or_else(|| format!("Unknown profile '{pname}' for local_pty agent"))?;
        (pname.to_string(), p)
    } else {
        let harness = ctx
            .inputs
            .get("harness")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(HarnessKind::parse)
            .unwrap_or(HarnessKind::Pi);
        if let Some((n, p)) = profiles
            .iter()
            .find(|(_, p)| p.harness == harness && p.allows_delegation())
        {
            (n.clone(), p.clone())
        } else if let Some((n, p)) = profiles.iter().find(|(_, p)| p.harness == harness) {
            (n.clone(), p.clone())
        } else {
            return Err(format!(
                "No configured profile for local_pty harness '{}'",
                harness.as_str()
            ));
        }
    };

    if !profile.harness_supports_delegation() {
        return Err(match profile.harness {
            HarnessKind::Agy => format!(
                "Profile '{name}' uses Antigravity (agy), which is disabled for background workflow workers. Use a `session.handoff` node for interactive agy sessions or choose a `pi` / opted-in `claude` profile."
            ),
            HarnessKind::Shell => {
                format!("Profile '{name}' is a plain shell and cannot run as a local_pty agent.")
            }
            _ => format!("Profile '{name}' does not support background workflow execution."),
        });
    }
    if !profile.allows_delegation() {
        return Err(format!(
            "Profile '{name}' is not enabled for background delegation. Enable 'Allow delegation' in Settings -> Profiles."
        ));
    }

    Ok((name, profile))
}

fn build_local_pty_prompt(
    ctx: &StepContext,
    exit_ports: &[ExitPortSpec],
    attachments: &[String],
    output_file: &Path,
) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "You are executing workflow step '{}' (run {}).\n\n",
        ctx.label, ctx.run_id
    ));
    if let Some(instr) = ctx.inputs.get("instructions").and_then(Value::as_str)
        && !instr.trim().is_empty()
    {
        out.push_str(instr.trim());
        out.push_str("\n\n");
    }
    for skill in &ctx.wired_skills {
        if let Some(body) = skill
            .get("config")
            .and_then(|c| c.get("body"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            out.push_str("Playbook guidance:\n");
            out.push_str(body.trim());
            out.push_str("\n\n");
        }
    }
    if !attachments.is_empty() {
        out.push_str("Attached local files:\n");
        for p in attachments {
            out.push_str(&format!("- {p}\n"));
        }
        out.push('\n');
    }
    let port_list: Vec<String> = exit_ports
        .iter()
        .map(|p| {
            if p.description.is_empty() {
                format!("- `{}`", p.port)
            } else {
                format!("- `{}`: {}", p.port, p.description)
            }
        })
        .collect();
    out.push_str("When finished, write a JSON file to `$ELIV_STEP_OUTPUT_PATH` (");
    out.push_str(&output_file.to_string_lossy());
    out.push_str(") with shape `{\"port\": \"<chosen_port>\", \"payload\": { ... }, \"summary\": \"...\"}` choosing one of:\n");
    out.push_str(&port_list.join("\n"));
    out.push('\n');
    out
}

pub(crate) fn parse_local_pty_outcome(
    file_content: Option<&str>,
    reply_text: Option<&str>,
    exit_ports: &[ExitPortSpec],
) -> Result<(String, Value, String), String> {
    if let Some(raw) = file_content
        && let Ok(parsed) = serde_json::from_str::<Value>(raw.trim())
    {
        return validate_pty_json_outcome(parsed, exit_ports);
    }
    if let Some(reply) = reply_text {
        if let Some(json_val) = extract_fenced_or_raw_json(reply)
            && let Ok(res) = validate_pty_json_outcome(json_val, exit_ports)
        {
            return Ok(res);
        }
        if exit_ports.len() == 1 {
            let port = exit_ports[0].port.clone();
            return Ok((port, json!({ "summary": reply }), reply.to_string()));
        }
        return Err(
            "local_pty worker did not write $ELIV_STEP_OUTPUT_PATH JSON to choose among multiple exit ports"
                .to_string(),
        );
    }
    Err(
        "local_pty worker produced neither $ELIV_STEP_OUTPUT_PATH nor an assistant reply"
            .to_string(),
    )
}

fn validate_pty_json_outcome(
    val: Value,
    exit_ports: &[ExitPortSpec],
) -> Result<(String, Value, String), String> {
    let port = val
        .get("port")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| (exit_ports.len() == 1).then(|| exit_ports[0].port.clone()))
        .ok_or_else(|| "Worker output JSON is missing a valid 'port' field".to_string())?;

    let spec = exit_ports
        .iter()
        .find(|p| p.port == port)
        .ok_or_else(|| format!("Worker selected unknown exit port '{port}'"))?;

    let payload = val.get("payload").cloned().unwrap_or_else(|| val.clone());
    if let Some(ref schema) = spec.schema
        && let Err(err) = validate_json_schema(schema, &payload, "$")
    {
        return Err(format!(
            "Worker output failed schema for exit port '{port}': {err}"
        ));
    }
    let summary = val
        .get("summary")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| payload.to_string());
    Ok((port, payload, summary))
}

fn extract_fenced_or_raw_json(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed)
        && v.is_object()
    {
        return Some(v);
    }
    if let Some(start) = trimmed.rfind("```json") {
        let tail = &trimmed[start + "```json".len()..];
        if let Some(end) = tail.find("```")
            && let Ok(v) = serde_json::from_str::<Value>(tail[..end].trim())
            && v.is_object()
        {
            return Some(v);
        }
    }
    None
}

fn start_of_utc_day_ms() -> i64 {
    let now = now_ms();
    now - now.rem_euclid(MS_PER_DAY)
}
