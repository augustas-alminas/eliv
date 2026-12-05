//! Restart-safe Cloud Managed Agent runner (`managed_agent`).
//!
//! Works generically over any [`ApiBackendProvider`](crate::api_providers::ApiBackendProvider)
//! with `ApiExecutionMode::ManagedAsync` (Anthropic Managed Agents, Google Gemini Managed
//! Interactions, or any future cloud managed provider):
//! - Launches a remote cloud session/interaction (or re-attaches to a persisted `remote_id`
//!   from `ctx.previous_trace` after a daemon restart without starting a duplicate billed session).
//! - Checkpoints `managed_resumable: true` + `remote_id` immediately via `on_progress`.
//! - Polls until terminal state with instant `watch::Receiver<bool>` cancellation (issuing
//!   provider-specific remote cancel/archive to stop cloud billing immediately).
//! - Accounts for both token costs and active session-hour fees (`cost_notice`), enforcing
//!   daily spend caps and `max_session_mins` / `timeout_secs` deadlines.
//! - Parses and validates declared Exit Port JSON outputs (with clean single-port prose fallback).

use crate::api_agent::{
    ExitPortSpec, assemble_system_prompt, parse_exit_ports, resolve_spend_cap_cents,
    truncate_chars, validate_json_schema,
};
use crate::api_client::{
    ApiClientConfig, ApiUsage, DirectApiClient, estimate_cost_cents, load_image_attachments,
};
use crate::api_providers::{ManagedSessionState, ManagedStartRequest};
use crate::engine::{StepContext, StepOutcome};
use crate::tools::WorkspaceToolScope;
use eliv_core::types::now_ms;
use eliv_core::workflows::{ApiBackendRecord, SecretScrubber};
use serde_json::{Map, Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::watch;

const DEFAULT_POLL_INTERVAL_SECS: u64 = 3;
const DEFAULT_MAX_SESSION_MINS: u64 = 15;

/// Callback invoked whenever a managed step's live checkpoint trace changes (e.g. immediately
/// after receiving `remote_id` so daemon restarts can resume polling cleanly).
pub type ManagedProgressCallback = Arc<dyn Fn(&Value) + Send + Sync>;

/// Runtime environment supplied by `eliv-server` (or tests) to execute a `managed_agent` step.
pub struct ManagedAgentEnv {
    pub client: DirectApiClient,
    pub backend: ApiBackendRecord,
    pub api_key: Option<String>,
    pub workspace: Option<WorkspaceToolScope>,
    pub run_attachments: Vec<String>,
    /// Spend already accrued today across workflow runs (in cents) for spend-cap enforcement.
    pub spent_today_cents: i64,
    /// Optional persistence callback invoked to save in-flight `trace_json` checkpoints.
    pub on_progress: Option<ManagedProgressCallback>,
    /// Optional cancellation watch receiver (`true` triggers immediate remote cancel).
    pub cancel_rx: Option<watch::Receiver<bool>>,
    /// Optional polling interval override (used in tests to avoid wall-clock delays).
    pub poll_interval_override: Option<Duration>,
}

/// Runs or resumes a `managed_agent` step against a `ManagedAsync` [`ApiBackendProvider`].
pub async fn run_managed_agent(
    ctx: &StepContext,
    env: ManagedAgentEnv,
    mut scrubber: SecretScrubber,
) -> StepOutcome {
    if let Some(ref key) = env.api_key {
        scrubber.add_secret(key.clone());
    }

    let Some(provider) = env.client.providers().get(env.backend.kind) else {
        return StepOutcome::Failed {
            error: format!(
                "No API provider registered for backend kind '{}'",
                env.backend.kind.as_str()
            ),
            trace: None,
        };
    };
    if !provider.supports_managed_async() {
        return StepOutcome::Failed {
            error: format!(
                "Backend '{}' ({}) uses synchronous direct_api execution; select a managed cloud backend or switch runner to 'direct_api'",
                env.backend.name,
                env.backend.kind.as_str()
            ),
            trace: None,
        };
    }

    let descriptor = provider.descriptor();
    let model = resolve_managed_model(ctx, &env.backend);
    if model.is_empty() {
        return StepOutcome::Failed {
            error: format!(
                "Managed agent '{}' has no model, agent_id, or agent_name configured on node or backend '{}'",
                ctx.node_id, env.backend.name
            ),
            trace: None,
        };
    }

    let exit_ports = parse_exit_ports(&ctx.inputs);
    let spend_cap_cents = resolve_spend_cap_cents(
        env.backend.daily_spend_cap_cents,
        ctx.limits.daily_spend_cap_cents,
    );

    let max_session_mins = env
        .backend
        .provider_config
        .get("max_session_mins")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_MAX_SESSION_MINS);
    let poll_interval = env.poll_interval_override.unwrap_or_else(|| {
        let secs = env
            .backend
            .provider_config
            .get("poll_interval_secs")
            .and_then(Value::as_u64)
            .unwrap_or(DEFAULT_POLL_INTERVAL_SECS)
            .max(1);
        Duration::from_secs(secs)
    });
    let archive_on_complete = env
        .backend
        .provider_config
        .get("archive_on_complete")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let step_timeout_secs = ctx
        .inputs
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .unwrap_or(ctx.limits.step_timeout_secs);
    let effective_deadline_secs = resolve_deadline_secs(step_timeout_secs, max_session_mins);

    let client_cfg = ApiClientConfig {
        kind: env.backend.kind,
        base_url: env.backend.base_url.clone(),
        api_key: env.api_key.clone(),
        timeout_secs: ctx.limits.step_timeout_secs,
        provider_config: env.backend.provider_config.clone(),
    };

    let ignored_local_tools_count = ctx.wired_tools.len();
    let mut cancel_rx = env.cancel_rx.clone();

    if is_cancelled(cancel_rx.as_ref()) {
        return StepOutcome::Cancelled {
            reason: "Workflow run cancelled before managed session launch".to_string(),
            trace: Some(json!({
                "runner": "managed_agent",
                "managed_resumable": false,
                "provider": descriptor.id,
                "backend": env.backend.name,
            })),
        };
    }

    // Resume an already-running remote session after daemon restart / retry when possible.
    let resumed_prev = extract_resumable_checkpoint(ctx.previous_trace.as_ref(), &env.backend.id);
    let (remote_id, started_at_ms, resumed, resumed_count, initial_state, mut initial_output) =
        if let Some(prev) = resumed_prev {
            (
                prev.remote_id,
                prev.started_at_ms,
                true,
                prev.resumed_count + 1,
                ManagedSessionState::Running,
                None,
            )
        } else {
            if spend_cap_cents > 0 && env.spent_today_cents >= spend_cap_cents {
                return StepOutcome::Failed {
                    error: format!(
                        "Daily spend cap ({spend_cap_cents} cents) exceeded before launching managed session"
                    ),
                    trace: Some(scrubber.scrub_json(&json!({
                        "runner": "managed_agent",
                        "managed_resumable": false,
                        "provider": descriptor.id,
                        "backend": env.backend.name,
                        "model": model,
                        "spent_today_cents": env.spent_today_cents,
                        "spend_cap_cents": spend_cap_cents,
                    }))),
                };
            }

            let system_prompt =
                build_managed_system_prompt(ctx, &env.workspace, &exit_ports).await;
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
            let images =
                tokio::task::spawn_blocking(move || load_image_attachments(&image_paths))
                    .await
                    .unwrap_or_default();
            let user_prompt = build_managed_user_prompt(ctx, images.len(), &exit_ports);

            let start_req = ManagedStartRequest {
                model: model.clone(),
                title: ctx.label.clone(),
                system_prompt,
                prompt: user_prompt,
                images,
                previous_remote_id: None,
                max_session_mins,
            };

            let handle = match env
                .client
                .managed_start(&client_cfg, &start_req, &scrubber)
                .await
            {
                Ok(h) => h,
                Err(err) => {
                    return StepOutcome::Failed {
                        error: format!("Managed agent launch failed: {err}"),
                        trace: Some(scrubber.scrub_json(&json!({
                            "runner": "managed_agent",
                            "managed_resumable": false,
                            "provider": descriptor.id,
                            "backend_id": env.backend.id,
                            "backend": env.backend.name,
                            "model": model,
                        }))),
                    };
                }
            };

            (
                handle.remote_id,
                now_ms(),
                false,
                0u32,
                handle.state,
                handle.initial_output,
            )
        };

    // Persist remote_id immediately so a daemon restart during polling can resume without double-billing.
    let mut poll_count: u32 = 0;
    let mut last_raw_status = if resumed {
        "resuming".to_string()
    } else {
        "running".to_string()
    };
    let checkpoint_trace = build_trace(TraceParams {
        managed_resumable: true,
        provider_id: &descriptor.id,
        backend: &env.backend,
        model: &model,
        remote_id: &remote_id,
        remote_status: &last_raw_status,
        started_at_ms,
        poll_count,
        resumed,
        resumed_count,
        active_duration_ms: 0,
        token_cost_cents: 0,
        session_cost_cents: 0,
        cost_notice: descriptor.cost_notice.as_ref().map(|c| c.summary.as_str()),
        ignored_local_tools_count,
        extra_detail: None,
    });
    if let Some(ref cb) = env.on_progress {
        cb(&scrubber.scrub_json(&checkpoint_trace));
    }

    let wall_start = Instant::now();
    let mut final_usage = ApiUsage::default();
    let mut final_active_ms: u64 = 0;
    let mut final_text = initial_output.take().unwrap_or_default();
    let mut extra_detail: Option<Value> = None;

    // Poll until terminal state (unless start already returned Completed with output).
    let skip_first_poll =
        initial_state == ManagedSessionState::Completed && !final_text.trim().is_empty();

    loop {
        if is_cancelled(cancel_rx.as_ref()) {
            let _ = env
                .client
                .managed_cancel(&client_cfg, &remote_id, &scrubber)
                .await;
            let trace = build_trace(TraceParams {
                managed_resumable: false,
                provider_id: &descriptor.id,
                backend: &env.backend,
                model: &model,
                remote_id: &remote_id,
                remote_status: "cancelled",
                started_at_ms,
                poll_count,
                resumed,
                resumed_count,
                active_duration_ms: final_active_ms,
                token_cost_cents: 0,
                session_cost_cents: 0,
                cost_notice: descriptor.cost_notice.as_ref().map(|c| c.summary.as_str()),
                ignored_local_tools_count,
                extra_detail: Some(json!({ "cancelled_remotely": true })),
            });
            return StepOutcome::Cancelled {
                reason: "Workflow run cancelled; remote managed session stopped".to_string(),
                trace: Some(scrubber.scrub_json(&trace)),
            };
        }

        if effective_deadline_secs > 0 {
            let elapsed_ms = (now_ms() - started_at_ms).max(0) as u64;
            if elapsed_ms >= effective_deadline_secs.saturating_mul(1000) {
                let _ = env
                    .client
                    .managed_cancel(&client_cfg, &remote_id, &scrubber)
                    .await;
                let trace = build_trace(TraceParams {
                    managed_resumable: false,
                    provider_id: &descriptor.id,
                    backend: &env.backend,
                    model: &model,
                    remote_id: &remote_id,
                    remote_status: "timed_out",
                    started_at_ms,
                    poll_count,
                    resumed,
                    resumed_count,
                    active_duration_ms: elapsed_ms,
                    token_cost_cents: 0,
                    session_cost_cents: 0,
                    cost_notice: descriptor.cost_notice.as_ref().map(|c| c.summary.as_str()),
                    ignored_local_tools_count,
                    extra_detail: Some(json!({ "timed_out": true, "deadline_secs": effective_deadline_secs })),
                });
                return StepOutcome::Failed {
                    error: format!(
                        "Managed agent '{}' timed out after {}s (remote session '{}' cancel requested)",
                        ctx.node_id, effective_deadline_secs, remote_id
                    ),
                    trace: Some(scrubber.scrub_json(&trace)),
                };
            }
        }

        if skip_first_poll {
            last_raw_status = "completed".to_string();
            break;
        }

        poll_count += 1;
        let poll = match env
            .client
            .managed_poll(&client_cfg, &remote_id, &scrubber)
            .await
        {
            Ok(p) => p,
            Err(err) => {
                // Keep `managed_resumable: true` on transient transport errors so Retry re-attaches!
                let trace = build_trace(TraceParams {
                    managed_resumable: true,
                    provider_id: &descriptor.id,
                    backend: &env.backend,
                    model: &model,
                    remote_id: &remote_id,
                    remote_status: &last_raw_status,
                    started_at_ms,
                    poll_count,
                    resumed,
                    resumed_count,
                    active_duration_ms: final_active_ms,
                    token_cost_cents: 0,
                    session_cost_cents: 0,
                    cost_notice: descriptor.cost_notice.as_ref().map(|c| c.summary.as_str()),
                    ignored_local_tools_count,
                    extra_detail: Some(json!({ "poll_error": err.to_string() })),
                });
                return StepOutcome::Failed {
                    error: format!("Managed agent poll failed for '{remote_id}': {err}"),
                    trace: Some(scrubber.scrub_json(&trace)),
                };
            }
        };

        final_usage = poll.usage;
        if poll.active_duration_ms > 0 {
            final_active_ms = poll.active_duration_ms;
        }
        if let Some(detail) = poll.detail {
            extra_detail = Some(detail);
        }
        let status_changed = poll.raw_status != last_raw_status;
        last_raw_status = poll.raw_status.clone();

        let live_token_cost =
            estimate_cost_cents(env.backend.kind, &model, final_usage, &env.backend.pricing);
        let live_session_cost = provider.estimate_managed_session_cost_cents(final_active_ms);
        if spend_cap_cents > 0
            && poll.state == ManagedSessionState::Running
            && env.spent_today_cents + live_token_cost + live_session_cost >= spend_cap_cents
        {
            let _ = env
                .client
                .managed_cancel(&client_cfg, &remote_id, &scrubber)
                .await;
            let trace = build_trace(TraceParams {
                managed_resumable: false,
                provider_id: &descriptor.id,
                backend: &env.backend,
                model: &model,
                remote_id: &remote_id,
                remote_status: "spend_cap_exceeded",
                started_at_ms,
                poll_count,
                resumed,
                resumed_count,
                active_duration_ms: final_active_ms,
                token_cost_cents: live_token_cost,
                session_cost_cents: live_session_cost,
                cost_notice: descriptor.cost_notice.as_ref().map(|c| c.summary.as_str()),
                ignored_local_tools_count,
                extra_detail: Some(json!({ "spend_cap_cents": spend_cap_cents })),
            });
            return StepOutcome::Failed {
                error: format!(
                    "Daily spend cap ({spend_cap_cents} cents) exceeded during managed session '{remote_id}'"
                ),
                trace: Some(scrubber.scrub_json(&trace)),
            };
        }

        match poll.state {
            ManagedSessionState::Running => {
                if status_changed
                    && let Some(ref cb) = env.on_progress
                {
                    let live_trace = build_trace(TraceParams {
                        managed_resumable: true,
                        provider_id: &descriptor.id,
                        backend: &env.backend,
                        model: &model,
                        remote_id: &remote_id,
                        remote_status: &last_raw_status,
                        started_at_ms,
                        poll_count,
                        resumed,
                        resumed_count,
                        active_duration_ms: final_active_ms,
                        token_cost_cents: live_token_cost,
                        session_cost_cents: live_session_cost,
                        cost_notice: descriptor.cost_notice.as_ref().map(|c| c.summary.as_str()),
                        ignored_local_tools_count,
                        extra_detail: extra_detail.clone(),
                    });
                    cb(&scrubber.scrub_json(&live_trace));
                }
                sleep_interruptible(poll_interval, cancel_rx.as_mut()).await;
            }
            ManagedSessionState::Completed => {
                if let Some(text) = poll.output_text {
                    final_text = text;
                }
                if poll.needs_output_fetch || final_text.trim().is_empty() {
                    match env
                        .client
                        .managed_fetch_output(&client_cfg, &remote_id, &scrubber)
                        .await
                    {
                        Ok(Some(fetched)) => {
                            if !fetched.output_text.trim().is_empty() {
                                final_text = fetched.output_text;
                            }
                            if let Some(u) = fetched.usage
                                && final_usage.input_tokens == 0
                                && final_usage.output_tokens == 0
                            {
                                final_usage = u;
                            }
                            if let Some(summary) = fetched.trace_summary {
                                extra_detail = Some(summary);
                            }
                            if let Some(err) = fetched.error
                                && final_text.trim().is_empty()
                            {
                                let trace = build_trace(TraceParams {
                                    managed_resumable: false,
                                    provider_id: &descriptor.id,
                                    backend: &env.backend,
                                    model: &model,
                                    remote_id: &remote_id,
                                    remote_status: "failed",
                                    started_at_ms,
                                    poll_count,
                                    resumed,
                                    resumed_count,
                                    active_duration_ms: final_active_ms,
                                    token_cost_cents: live_token_cost,
                                    session_cost_cents: live_session_cost,
                                    cost_notice: descriptor
                                        .cost_notice
                                        .as_ref()
                                        .map(|c| c.summary.as_str()),
                                    ignored_local_tools_count,
                                    extra_detail,
                                });
                                return StepOutcome::Failed {
                                    error: format!("Managed session reported error: {err}"),
                                    trace: Some(scrubber.scrub_json(&trace)),
                                };
                            }
                        }
                        Ok(None) => {}
                        Err(err) => {
                            let trace = build_trace(TraceParams {
                                managed_resumable: true,
                                provider_id: &descriptor.id,
                                backend: &env.backend,
                                model: &model,
                                remote_id: &remote_id,
                                remote_status: &last_raw_status,
                                started_at_ms,
                                poll_count,
                                resumed,
                                resumed_count,
                                active_duration_ms: final_active_ms,
                                token_cost_cents: live_token_cost,
                                session_cost_cents: live_session_cost,
                                cost_notice: descriptor
                                    .cost_notice
                                    .as_ref()
                                    .map(|c| c.summary.as_str()),
                                ignored_local_tools_count,
                                extra_detail,
                            });
                            return StepOutcome::Failed {
                                error: format!(
                                    "Failed to fetch managed session output for '{remote_id}': {err}"
                                ),
                                trace: Some(scrubber.scrub_json(&trace)),
                            };
                        }
                    }
                }
                break;
            }
            ManagedSessionState::RequiresAction => {
                let trace = build_trace(TraceParams {
                    managed_resumable: false,
                    provider_id: &descriptor.id,
                    backend: &env.backend,
                    model: &model,
                    remote_id: &remote_id,
                    remote_status: &last_raw_status,
                    started_at_ms,
                    poll_count,
                    resumed,
                    resumed_count,
                    active_duration_ms: final_active_ms,
                    token_cost_cents: live_token_cost,
                    session_cost_cents: live_session_cost,
                    cost_notice: descriptor.cost_notice.as_ref().map(|c| c.summary.as_str()),
                    ignored_local_tools_count,
                    extra_detail,
                });
                return StepOutcome::Failed {
                    error: format!(
                        "Managed session '{remote_id}' paused in 'requires_action' state awaiting external input"
                    ),
                    trace: Some(scrubber.scrub_json(&trace)),
                };
            }
            ManagedSessionState::Failed => {
                let msg = poll
                    .error
                    .unwrap_or_else(|| format!("Managed session '{remote_id}' failed remotely"));
                let trace = build_trace(TraceParams {
                    managed_resumable: false,
                    provider_id: &descriptor.id,
                    backend: &env.backend,
                    model: &model,
                    remote_id: &remote_id,
                    remote_status: &last_raw_status,
                    started_at_ms,
                    poll_count,
                    resumed,
                    resumed_count,
                    active_duration_ms: final_active_ms,
                    token_cost_cents: live_token_cost,
                    session_cost_cents: live_session_cost,
                    cost_notice: descriptor.cost_notice.as_ref().map(|c| c.summary.as_str()),
                    ignored_local_tools_count,
                    extra_detail,
                });
                return StepOutcome::Failed {
                    error: scrubber.scrub_str(&msg),
                    trace: Some(scrubber.scrub_json(&trace)),
                };
            }
            ManagedSessionState::Cancelled => {
                let trace = build_trace(TraceParams {
                    managed_resumable: false,
                    provider_id: &descriptor.id,
                    backend: &env.backend,
                    model: &model,
                    remote_id: &remote_id,
                    remote_status: &last_raw_status,
                    started_at_ms,
                    poll_count,
                    resumed,
                    resumed_count,
                    active_duration_ms: final_active_ms,
                    token_cost_cents: live_token_cost,
                    session_cost_cents: live_session_cost,
                    cost_notice: descriptor.cost_notice.as_ref().map(|c| c.summary.as_str()),
                    ignored_local_tools_count,
                    extra_detail,
                });
                return StepOutcome::Cancelled {
                    reason: format!("Remote managed session '{remote_id}' was cancelled"),
                    trace: Some(scrubber.scrub_json(&trace)),
                };
            }
        }
    }

    // Best-effort archive on completion when configured (e.g. Anthropic Managed Agents).
    let should_archive_on_complete = archive_on_complete
        && (env
            .backend
            .provider_config
            .contains_key("archive_on_complete")
            || descriptor
                .cost_notice
                .as_ref()
                .is_some_and(|c| c.active_session_hour_usd > 0.0));
    if should_archive_on_complete {
        let _ = env
            .client
            .managed_cancel(&client_cfg, &remote_id, &scrubber)
            .await;
    }

    // Fall back to observed active wall duration when a session-hour-billed provider omits active_ms.
    if final_active_ms == 0
        && descriptor
            .cost_notice
            .as_ref()
            .is_some_and(|c| c.active_session_hour_usd > 0.0)
    {
        final_active_ms = wall_start.elapsed().as_millis().max(1) as u64;
    }

    let token_cost_cents =
        estimate_cost_cents(env.backend.kind, &model, final_usage, &env.backend.pricing);
    let session_cost_cents = provider.estimate_managed_session_cost_cents(final_active_ms);
    let total_cost_cents = token_cost_cents + session_cost_cents;

    let (chosen_port, payload, summary) = match parse_managed_outcome(&final_text, &exit_ports) {
        Ok(tuple) => tuple,
        Err(err) => {
            let trace = build_trace(TraceParams {
                managed_resumable: false,
                provider_id: &descriptor.id,
                backend: &env.backend,
                model: &model,
                remote_id: &remote_id,
                remote_status: &last_raw_status,
                started_at_ms,
                poll_count,
                resumed,
                resumed_count,
                active_duration_ms: final_active_ms,
                token_cost_cents,
                session_cost_cents,
                cost_notice: descriptor.cost_notice.as_ref().map(|c| c.summary.as_str()),
                ignored_local_tools_count,
                extra_detail: Some(json!({ "raw_output": truncate_chars(&final_text, 4000) })),
            });
            return StepOutcome::Failed {
                error: err,
                trace: Some(scrubber.scrub_json(&trace)),
            };
        }
    };

    let mut out_map = Map::new();
    out_map.insert("port".into(), json!(chosen_port));
    out_map.insert("result".into(), payload.clone());
    out_map.insert("text".into(), json!(summary));
    out_map.insert(chosen_port.clone(), payload);
    out_map.insert("remote_id".into(), json!(remote_id));

    let trace = build_trace(TraceParams {
        managed_resumable: false,
        provider_id: &descriptor.id,
        backend: &env.backend,
        model: &model,
        remote_id: &remote_id,
        remote_status: &last_raw_status,
        started_at_ms,
        poll_count,
        resumed,
        resumed_count,
        active_duration_ms: final_active_ms,
        token_cost_cents,
        session_cost_cents,
        cost_notice: descriptor.cost_notice.as_ref().map(|c| c.summary.as_str()),
        ignored_local_tools_count,
        extra_detail,
    });

    StepOutcome::Completed {
        selected_ports: vec![chosen_port],
        output: scrubber.scrub_json(&Value::Object(out_map)),
        trace: Some(scrubber.scrub_json(&trace)),
        turns_used: i64::from(poll_count.max(1)),
        input_tokens: final_usage.input_tokens,
        output_tokens: final_usage.output_tokens,
        est_cost_cents: total_cost_cents,
        session_id: None,
    }
}

// ---------------------------------------------------------------------------
// Helpers: checkpoint extraction, prompt assembly, exit-port parsing
// ---------------------------------------------------------------------------

struct ResumableCheckpoint {
    remote_id: String,
    started_at_ms: i64,
    resumed_count: u32,
}

fn extract_resumable_checkpoint(
    previous_trace: Option<&Value>,
    backend_id: &str,
) -> Option<ResumableCheckpoint> {
    let trace = previous_trace?;
    if !trace
        .get("managed_resumable")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return None;
    }
    if let Some(prev_backend) = trace.get("backend_id").and_then(Value::as_str)
        && prev_backend != backend_id
    {
        return None;
    }
    let remote_id = trace
        .get("remote_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let status = trace
        .get("remote_status")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(
        status.as_str(),
        "failed" | "cancelled" | "terminated" | "archived" | "timed_out" | "spend_cap_exceeded"
    ) {
        return None;
    }
    let started_at_ms = trace
        .get("started_at_ms")
        .and_then(Value::as_i64)
        .unwrap_or_else(now_ms);
    let resumed_count = trace
        .get("resumed_count")
        .and_then(Value::as_u64)
        .unwrap_or(0) as u32;
    Some(ResumableCheckpoint {
        remote_id,
        started_at_ms,
        resumed_count,
    })
}

fn resolve_managed_model(ctx: &StepContext, backend: &ApiBackendRecord) -> String {
    ctx.inputs
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| backend.default_model.clone())
        .or_else(|| backend.models.first().cloned())
        .or_else(|| {
            backend
                .provider_config
                .get("agent_id")
                .or_else(|| backend.provider_config.get("agent_name"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_default()
}

fn resolve_deadline_secs(step_timeout_secs: u64, max_session_mins: u64) -> u64 {
    let session_secs = max_session_mins.saturating_mul(60);
    match (step_timeout_secs, session_secs) {
        (0, 0) => 0,
        (a, 0) => a,
        (0, b) => b,
        (a, b) => a.min(b),
    }
}

fn is_cancelled(cancel_rx: Option<&watch::Receiver<bool>>) -> bool {
    cancel_rx.is_some_and(|rx| *rx.borrow())
}

async fn sleep_interruptible(duration: Duration, cancel_rx: Option<&mut watch::Receiver<bool>>) {
    if duration.is_zero() {
        tokio::task::yield_now().await;
        return;
    }
    match cancel_rx {
        Some(rx) => {
            tokio::select! {
                _ = tokio::time::sleep(duration) => {}
                _ = rx.changed() => {}
            }
        }
        None => tokio::time::sleep(duration).await,
    }
}

async fn build_managed_system_prompt(
    ctx: &StepContext,
    workspace: &Option<WorkspaceToolScope>,
    exit_ports: &[ExitPortSpec],
) -> String {
    let base = assemble_system_prompt(ctx, workspace, exit_ports).await;
    // Strip the Direct API `emit_outcome` instruction tail and replace with JSON output guidance.
    let prefix = base
        .split("## Completion Contract")
        .next()
        .unwrap_or(&base)
        .trim_end();
    let port_lines: Vec<String> = exit_ports
        .iter()
        .map(|p| {
            let mut line = format!("- `{}`", p.port);
            if !p.description.is_empty() {
                line.push_str(&format!(": {}", p.description));
            }
            if let Some(ref schema) = p.schema {
                line.push_str(&format!(" — schema: `{schema}`"));
            }
            line
        })
        .collect();
    format!(
        "{prefix}\n\n## Completion Contract\nFinish your final response with a JSON code block (` ```json ... ``` `) of shape `{{\"port\": \"<chosen_port>\", \"payload\": {{ ... }}, \"summary\": \"...\"}}` choosing one of:\n{}",
        port_lines.join("\n")
    )
}

fn build_managed_user_prompt(
    ctx: &StepContext,
    image_count: usize,
    exit_ports: &[ExitPortSpec],
) -> String {
    let payload_str =
        serde_json::to_string_pretty(&ctx.trigger_payload).unwrap_or_else(|_| "{}".to_string());
    let truncated_payload = truncate_chars(&payload_str, 12_000);
    let mut out = format!("Trigger payload:\n```json\n{truncated_payload}\n```");
    if image_count > 0 {
        out.push_str(&format!(
            "\n\n({image_count} image attachment(s) are included in this message.)"
        ));
    }
    let names: Vec<&str> = exit_ports.iter().map(|p| p.port.as_str()).collect();
    out.push_str(&format!(
        "\n\nComplete the task and end with a JSON block selecting one exit port ({}).",
        names.join(", ")
    ));
    out
}

pub fn parse_managed_outcome(
    output_text: &str,
    exit_ports: &[ExitPortSpec],
) -> Result<(String, Value, String), String> {
    let trimmed = output_text.trim();
    if trimmed.is_empty() {
        return Err("Managed cloud agent completed with empty output".to_string());
    }
    if let Some(val) = extract_fenced_or_raw_json(trimmed) {
        return validate_managed_json_outcome(val, exit_ports);
    }
    if exit_ports.len() == 1 {
        let spec = &exit_ports[0];
        let fallback = json!({ "summary": trimmed, "text": trimmed });
        if let Some(ref schema) = spec.schema {
            validate_json_schema(schema, &fallback, "$").map_err(|err| {
                format!(
                    "Managed agent plain-text output failed schema for exit port '{}': {err}",
                    spec.port
                )
            })?;
        }
        return Ok((spec.port.clone(), fallback, trimmed.to_string()));
    }
    Err(
        "Managed agent output did not include a JSON block selecting among multiple exit ports"
            .to_string(),
    )
}

fn validate_managed_json_outcome(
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
        .ok_or_else(|| "Managed agent output JSON is missing a valid 'port' field".to_string())?;

    let spec = exit_ports
        .iter()
        .find(|p| p.port == port)
        .ok_or_else(|| format!("Managed agent selected unknown exit port '{port}'"))?;

    let payload = val.get("payload").cloned().unwrap_or_else(|| val.clone());
    if let Some(ref schema) = spec.schema
        && let Err(err) = validate_json_schema(schema, &payload, "$")
    {
        return Err(format!(
            "Managed agent output failed schema for exit port '{port}': {err}"
        ));
    }
    let summary = val
        .get("summary")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| payload.get("summary").and_then(Value::as_str).map(str::to_string))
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

struct TraceParams<'a> {
    managed_resumable: bool,
    provider_id: &'a str,
    backend: &'a ApiBackendRecord,
    model: &'a str,
    remote_id: &'a str,
    remote_status: &'a str,
    started_at_ms: i64,
    poll_count: u32,
    resumed: bool,
    resumed_count: u32,
    active_duration_ms: u64,
    token_cost_cents: i64,
    session_cost_cents: i64,
    cost_notice: Option<&'a str>,
    ignored_local_tools_count: usize,
    extra_detail: Option<Value>,
}

fn build_trace(p: TraceParams<'_>) -> Value {
    let mut map = Map::new();
    map.insert("runner".into(), json!("managed_agent"));
    map.insert("managed_resumable".into(), json!(p.managed_resumable));
    map.insert("provider".into(), json!(p.provider_id));
    map.insert("backend_id".into(), json!(p.backend.id));
    map.insert("backend".into(), json!(p.backend.name));
    map.insert("model".into(), json!(p.model));
    map.insert("remote_id".into(), json!(p.remote_id));
    map.insert("remote_status".into(), json!(p.remote_status));
    map.insert("started_at_ms".into(), json!(p.started_at_ms));
    map.insert("poll_count".into(), json!(p.poll_count));
    map.insert("resumed".into(), json!(p.resumed));
    map.insert("resumed_count".into(), json!(p.resumed_count));
    if p.active_duration_ms > 0 {
        map.insert("active_duration_ms".into(), json!(p.active_duration_ms));
    }
    if p.token_cost_cents > 0 || p.session_cost_cents > 0 {
        map.insert("token_cost_cents".into(), json!(p.token_cost_cents));
        map.insert("session_cost_cents".into(), json!(p.session_cost_cents));
    }
    if let Some(notice) = p.cost_notice {
        map.insert("cost_notice".into(), json!(notice));
    }
    if p.ignored_local_tools_count > 0 {
        map.insert(
            "ignored_local_tools_count".into(),
            json!(p.ignored_local_tools_count),
        );
    }
    if let Some(detail) = p.extra_detail {
        map.insert("detail".into(), detail);
    }
    Value::Object(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api_client::ApiHttpTransport;
    use crate::api_providers::HttpMethod;
    use crate::engine::{BoxFuture, ExecutionLimits};
    use eliv_core::workflows::ApiBackendKind;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    type ScriptedHandler = Box<
        dyn Fn(HttpMethod, &str, &[(String, String)], Option<&Value>) -> Result<(u16, String), String>
            + Send
            + Sync,
    >;

    struct ScriptedTransport {
        handler: ScriptedHandler,
    }

    impl ApiHttpTransport for ScriptedTransport {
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
            let res = (self.handler)(method, url, headers, body);
            Box::pin(async move { res })
        }
    }

    fn backend(
        kind: ApiBackendKind,
        provider_config: BTreeMap<String, Value>,
        daily_spend_cap_cents: Option<i64>,
    ) -> ApiBackendRecord {
        ApiBackendRecord {
            id: format!("bk-{}", kind.as_str()),
            name: format!("Test {}", kind.as_str()),
            kind,
            base_url: None,
            secret_ref: Some("{{secret.api_key}}".into()),
            default_model: Some(match kind {
                ApiBackendKind::ClaudeManaged => "claude-sonnet-4-6".into(),
                ApiBackendKind::GeminiManaged => "gemini-2.5-pro".into(),
                _ => "test-model".into(),
            }),
            models: vec![],
            max_concurrent: 2,
            daily_spend_cap_cents,
            pricing: BTreeMap::new(),
            provider_config,
            created_at: 0,
            updated_at: 0,
        }
    }

    fn sample_ctx(previous_trace: Option<Value>, outputs: Value) -> StepContext {
        StepContext {
            run_id: "run-managed-1".into(),
            node_id: "agent_cloud".into(),
            node_kind: "agent".into(),
            label: "Cloud Reviewer".into(),
            step_id: Some(42),
            previous_trace,
            inputs: json!({
                "runner": "managed_agent",
                "instructions": "Review the architecture.",
                "outputs": outputs
            }),
            wired_tools: vec![],
            wired_skills: vec![],
            trigger_payload: json!({ "pr": 142 }),
            limits: ExecutionLimits::default(),
        }
    }

    #[tokio::test]
    async fn claude_managed_runs_start_poll_events_archive_and_accounts_session_hour_cost() {
        let calls: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let poll_hits = Arc::new(Mutex::new(0u32));
        let calls_ref = Arc::clone(&calls);
        let polls_ref = Arc::clone(&poll_hits);

        let transport = Arc::new(ScriptedTransport {
            handler: Box::new(move |method, url, headers, body| {
                // Verify required Anthropic Managed Agents headers
                assert!(
                    headers
                        .iter()
                        .any(|(k, v)| k == "anthropic-beta" && v == "managed-agents-2026-04-01"),
                    "expected managed-agents beta header, got {headers:?}"
                );
                assert!(headers.iter().any(|(k, v)| k == "x-api-key" && v == "sk-ant-test-secret"));
                calls_ref
                    .lock()
                    .unwrap()
                    .push((format!("{method:?}"), url.to_string()));

                if method == HttpMethod::Post && url.ends_with("/v1/sessions") {
                    let b = body.unwrap();
                    assert_eq!(b["agent"], "agent_01custom");
                    assert_eq!(b["environment_id"], "env_01sandbox");
                    return Ok((
                        200,
                        json!({ "id": "sess_01cloud", "status": "running" }).to_string(),
                    ));
                }
                if method == HttpMethod::Get && url.ends_with("/v1/sessions/sess_01cloud") {
                    let mut n = polls_ref.lock().unwrap();
                    *n += 1;
                    if *n == 1 {
                        return Ok((
                            200,
                            json!({ "id": "sess_01cloud", "status": "running" }).to_string(),
                        ));
                    }
                    return Ok((
                        200,
                        json!({
                            "id": "sess_01cloud",
                            "status": "idle",
                            "usage": {
                                "input_tokens": 2000,
                                "output_tokens": 500,
                                "active_ms": 1_800_000
                            }
                        })
                        .to_string(),
                    ));
                }
                if method == HttpMethod::Get && url.ends_with("/v1/sessions/sess_01cloud/events") {
                    return Ok((
                        200,
                        json!({
                            "data": [
                                { "type": "user.message", "content": [{ "type": "text", "text": "go" }] },
                                {
                                    "type": "agent.message",
                                    "content": [{
                                        "type": "text",
                                        "text": "Done.\n```json\n{\"port\":\"lgtm\",\"payload\":{\"summary\":\"Clean architecture\"},\"summary\":\"Clean architecture\"}\n```"
                                    }]
                                },
                                { "type": "session.status_idle" }
                            ]
                        })
                        .to_string(),
                    ));
                }
                if method == HttpMethod::Post && url.ends_with("/v1/sessions/sess_01cloud/archive") {
                    return Ok((200, json!({ "id": "sess_01cloud", "status": "archived" }).to_string()));
                }
                Err(format!("unexpected request {method:?} {url}"))
            }),
        });

        let mut pcfg = BTreeMap::new();
        pcfg.insert("agent_id".into(), json!("agent_01custom"));
        pcfg.insert("environment_id".into(), json!("env_01sandbox"));

        let checkpoints: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let cp_ref = Arc::clone(&checkpoints);
        let env = ManagedAgentEnv {
            client: DirectApiClient::from_transport(transport),
            backend: backend(ApiBackendKind::ClaudeManaged, pcfg, None),
            api_key: Some("sk-ant-test-secret".into()),
            workspace: None,
            run_attachments: vec![],
            spent_today_cents: 0,
            on_progress: Some(Arc::new(move |t| cp_ref.lock().unwrap().push(t.clone()))),
            cancel_rx: None,
            poll_interval_override: Some(Duration::ZERO),
        };

        let ctx = sample_ctx(
            None,
            json!([
                {
                    "port": "lgtm",
                    "label": "LGTM",
                    "schema": { "type": "object", "required": ["summary"] }
                },
                { "port": "needs_changes", "label": "Needs Changes" }
            ]),
        );

        let outcome = run_managed_agent(&ctx, env, SecretScrubber::new()).await;
        match outcome {
            StepOutcome::Completed {
                selected_ports,
                output,
                trace,
                input_tokens,
                output_tokens,
                est_cost_cents,
                ..
            } => {
                assert_eq!(selected_ports, vec!["lgtm"]);
                assert_eq!(output["lgtm"]["summary"], "Clean architecture");
                assert_eq!(output["remote_id"], "sess_01cloud");
                assert_eq!(input_tokens, 2000);
                assert_eq!(output_tokens, 500);
                // 30 mins active at $0.08/hr = 4 cents session fee + >=2 cents token cost
                let tr = trace.unwrap();
                assert_eq!(tr["session_cost_cents"], 4);
                assert_eq!(tr["managed_resumable"], false);
                assert!(est_cost_cents >= 5);
            }
            other => panic!("expected Completed, got {other:?}"),
        }

        // Verify checkpoint recorded managed_resumable: true right after launch
        let cps = checkpoints.lock().unwrap();
        assert!(!cps.is_empty());
        assert_eq!(cps[0]["managed_resumable"], true);
        assert_eq!(cps[0]["remote_id"], "sess_01cloud");

        // Verify exact call sequence: start -> poll (running) -> poll (idle) -> events -> archive
        let recorded = calls.lock().unwrap();
        assert_eq!(recorded.len(), 5);
        assert!(recorded[0].1.ends_with("/v1/sessions"));
        assert!(recorded[3].1.ends_with("/v1/sessions/sess_01cloud/events"));
        assert!(recorded[4].1.ends_with("/v1/sessions/sess_01cloud/archive"));
    }

    #[tokio::test]
    async fn gemini_managed_uses_background_interactions_and_strict_header_auth() {
        let polls = Arc::new(Mutex::new(0u32));
        let polls_ref = Arc::clone(&polls);

        let transport = Arc::new(ScriptedTransport {
            handler: Box::new(move |method, url, headers, body| {
                assert!(!url.contains("key="), "API key must never be in query string");
                assert!(
                    headers
                        .iter()
                        .any(|(k, v)| k == "x-goog-api-key" && v == "AIza-test-secret")
                );
                if method == HttpMethod::Post && url.ends_with("/v1beta/interactions") {
                    let b = body.unwrap();
                    assert_eq!(b["agent"], "deep-research-pro-preview-12-2025");
                    assert_eq!(b["background"], true);
                    assert_eq!(b["store"], true);
                    return Ok((
                        200,
                        json!({ "id": "v1_interaction_99", "status": "in_progress" }).to_string(),
                    ));
                }
                if method == HttpMethod::Get
                    && url.ends_with("/v1beta/interactions/v1_interaction_99")
                {
                    let mut n = polls_ref.lock().unwrap();
                    *n += 1;
                    if *n == 1 {
                        return Ok((
                            200,
                            json!({ "id": "v1_interaction_99", "status": "in_progress" })
                                .to_string(),
                        ));
                    }
                    return Ok((
                        200,
                        json!({
                            "id": "v1_interaction_99",
                            "status": "completed",
                            "usage": {
                                "total_input_tokens": 1200,
                                "total_output_tokens": 800,
                                "total_thought_tokens": 400
                            },
                            "steps": [
                                { "type": "thought", "signature": "sig" },
                                {
                                    "type": "model_output",
                                    "content": [{ "type": "text", "text": "Research report ready." }]
                                }
                            ]
                        })
                        .to_string(),
                    ));
                }
                Err(format!("unexpected request {method:?} {url}"))
            }),
        });

        let mut pcfg = BTreeMap::new();
        pcfg.insert("agent_name".into(), json!("deep-research-pro-preview-12-2025"));

        let env = ManagedAgentEnv {
            client: DirectApiClient::from_transport(transport),
            backend: backend(ApiBackendKind::GeminiManaged, pcfg, None),
            api_key: Some("AIza-test-secret".into()),
            workspace: None,
            run_attachments: vec![],
            spent_today_cents: 0,
            on_progress: None,
            cancel_rx: None,
            poll_interval_override: Some(Duration::ZERO),
        };

        let ctx = sample_ctx(None, json!([{ "port": "done", "label": "Done" }]));
        let outcome = run_managed_agent(&ctx, env, SecretScrubber::new()).await;
        match outcome {
            StepOutcome::Completed {
                selected_ports,
                output,
                input_tokens,
                output_tokens,
                ..
            } => {
                assert_eq!(selected_ports, vec!["done"]);
                assert_eq!(output["text"], "Research report ready.");
                assert_eq!(input_tokens, 1200);
                assert_eq!(output_tokens, 1200);
            }
            other => panic!("expected Completed, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn resumes_persisted_remote_id_without_spawning_duplicate_cloud_session() {
        let start_calls = Arc::new(Mutex::new(0u32));
        let start_ref = Arc::clone(&start_calls);

        let transport = Arc::new(ScriptedTransport {
            handler: Box::new(move |method, url, _, _| {
                if method == HttpMethod::Post && url.ends_with("/v1beta/interactions") {
                    *start_ref.lock().unwrap() += 1;
                    return Err("must not start a new session when resuming!".into());
                }
                if method == HttpMethod::Get
                    && url.ends_with("/v1beta/interactions/v1_existing_after_boot")
                {
                    return Ok((
                        200,
                        json!({
                            "id": "v1_existing_after_boot",
                            "status": "completed",
                            "output_text": "Recovered cleanly across restart."
                        })
                        .to_string(),
                    ));
                }
                Err(format!("unexpected {method:?} {url}"))
            }),
        });

        let bk = backend(ApiBackendKind::GeminiManaged, BTreeMap::new(), None);
        let prev_trace = json!({
            "runner": "managed_agent",
            "managed_resumable": true,
            "backend_id": bk.id,
            "remote_id": "v1_existing_after_boot",
            "remote_status": "in_progress",
            "started_at_ms": now_ms() - 5000,
            "resumed_count": 0
        });

        let env = ManagedAgentEnv {
            client: DirectApiClient::from_transport(transport),
            backend: bk,
            api_key: Some("AIza-resume-key".into()),
            workspace: None,
            run_attachments: vec![],
            spent_today_cents: 0,
            on_progress: None,
            cancel_rx: None,
            poll_interval_override: Some(Duration::ZERO),
        };
        let ctx = sample_ctx(Some(prev_trace), json!([{ "port": "done" }]));
        let outcome = run_managed_agent(&ctx, env, SecretScrubber::new()).await;

        assert_eq!(*start_calls.lock().unwrap(), 0);
        match outcome {
            StepOutcome::Completed { output, trace, .. } => {
                assert_eq!(output["text"], "Recovered cleanly across restart.");
                let tr = trace.unwrap();
                assert_eq!(tr["resumed"], true);
                assert_eq!(tr["resumed_count"], 1);
            }
            other => panic!("expected Completed on resume, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn cancellation_invokes_remote_cancel_and_returns_cancelled_outcome() {
        let cancelled_remote = Arc::new(Mutex::new(false));
        let cancel_flag = Arc::clone(&cancelled_remote);
        let (tx, rx) = watch::channel(false);
        let tx_arc = Arc::new(Mutex::new(Some(tx)));
        let tx_ref = Arc::clone(&tx_arc);

        let transport = Arc::new(ScriptedTransport {
            handler: Box::new(move |method, url, _, _| {
                if method == HttpMethod::Post && url.ends_with("/v1beta/interactions") {
                    return Ok((
                        200,
                        json!({ "id": "v1_cancel_me", "status": "in_progress" }).to_string(),
                    ));
                }
                if method == HttpMethod::Get && url.ends_with("/v1beta/interactions/v1_cancel_me") {
                    // Signal cancellation right after first poll
                    if let Some(sender) = tx_ref.lock().unwrap().take() {
                        let _ = sender.send(true);
                    }
                    return Ok((
                        200,
                        json!({ "id": "v1_cancel_me", "status": "in_progress" }).to_string(),
                    ));
                }
                if method == HttpMethod::Post
                    && url.ends_with("/v1beta/interactions/v1_cancel_me/cancel")
                {
                    *cancel_flag.lock().unwrap() = true;
                    return Ok((
                        200,
                        json!({ "id": "v1_cancel_me", "status": "cancelled" }).to_string(),
                    ));
                }
                Err(format!("unexpected {method:?} {url}"))
            }),
        });

        let env = ManagedAgentEnv {
            client: DirectApiClient::from_transport(transport),
            backend: backend(ApiBackendKind::GeminiManaged, BTreeMap::new(), None),
            api_key: Some("AIza-cancel-key".into()),
            workspace: None,
            run_attachments: vec![],
            spent_today_cents: 0,
            on_progress: None,
            cancel_rx: Some(rx),
            poll_interval_override: Some(Duration::from_secs(30)),
        };
        let ctx = sample_ctx(None, json!([{ "port": "done" }]));
        let outcome = run_managed_agent(&ctx, env, SecretScrubber::new()).await;

        assert!(*cancelled_remote.lock().unwrap());
        assert!(matches!(outcome, StepOutcome::Cancelled { .. }));
    }

    #[tokio::test]
    async fn preflight_spend_cap_blocks_remote_launch() {
        let transport = Arc::new(ScriptedTransport {
            handler: Box::new(|_, _, _, _| Err("should never call transport".into())),
        });
        let env = ManagedAgentEnv {
            client: DirectApiClient::from_transport(transport),
            backend: backend(ApiBackendKind::ClaudeManaged, BTreeMap::new(), Some(250)),
            api_key: Some("sk-ant-cap".into()),
            workspace: None,
            run_attachments: vec![],
            spent_today_cents: 250,
            on_progress: None,
            cancel_rx: None,
            poll_interval_override: Some(Duration::ZERO),
        };
        let ctx = sample_ctx(None, json!([{ "port": "done" }]));
        let outcome = run_managed_agent(&ctx, env, SecretScrubber::new()).await;
        assert!(
            matches!(outcome, StepOutcome::Failed { ref error, .. } if error.contains("spend cap")),
            "expected spend cap failure, got {outcome:?}"
        );
    }
}
