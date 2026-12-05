//! Daemon-side workflow execution coordinator (`WorkflowCoordinator`) bridging `eliv-workflow`
//! to SQLite checkpoints, OS keyring secret resolution, per-backend concurrency semaphores,
//! live WebSocket `workflow.*` events, `session.handoff`, ToS-safe `local_pty` workflow workers,
//! `action.github_pr`, `action.command`, `action.http`, `notify.eliv`, retry-from-failed-step,
//! and approval-gate resumption.

use crate::routes::{ApiError, CreateSessionReq, spawn_interactive_session};
use crate::state::AppState;
use crate::workflows::build_live_type_registry;
use eliv_core::config::{ProfileConfig, normalize_path};
use eliv_core::db::NewSession;
use eliv_core::git::GitSnapshot;
use eliv_core::types::{
    HarnessKind, ProjectRecord, ServerEvent, SessionKind, SessionRecord, SessionStatus,
    TitleSource, now_ms,
};
use eliv_core::workflows::{
    ApiBackendRecord, DecideWorkflowApproval, NewWorkflowRun, ProjectWorkflowRecord,
    SecretScrubber, WorkflowApprovalRecord, WorkflowApprovalStatus, WorkflowRunRecord,
    WorkflowRunStatus, WorkflowTriggerKind,
};
use eliv_providers::{NormalizedHookEvent, SessionContext, TurnHookEvent};
use eliv_workflow::tools::WorkspaceToolScope;
use eliv_workflow::{
    BackendLimiter, BoxFuture, DbCheckpointStore, DirectApiAgentEnv, DirectApiClient,
    ExecutionLimits, ExitPortSpec, NodeRegistry, ResumedApproval, RunOptions, SecretRenderer,
    SimulatedOutcome, StepContext, StepOutcome, StepRunner, WorkflowEngine, WorkflowGraph,
    build_http_client, parse_exit_ports, run_direct_api_agent, validate_graph,
    validate_json_schema,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;
use tracing::warn;

const MS_PER_DAY: i64 = 86_400_000;
const HTTP_ACTION_MAX_BODY_BYTES: usize = 64 * 1024;
const CMD_ACTION_MAX_OUTPUT_BYTES: usize = 64 * 1024;
const GH_ACTION_TIMEOUT: Duration = Duration::from_secs(20);
const DEFAULT_CMD_TIMEOUT_SECS: u64 = 300;

#[derive(Debug, Clone)]
enum WorkflowPtyCompletion {
    TurnEnded {
        last_assistant_message: Option<String>,
        error: Option<String>,
    },
    ProcessExited {
        exit_code: i32,
    },
}

#[derive(Clone)]
pub struct WorkflowCoordinator {
    limiter: BackendLimiter,
    http: Option<reqwest::Client>,
    pty_waiters: Arc<Mutex<HashMap<String, oneshot::Sender<WorkflowPtyCompletion>>>>,
    #[cfg(test)]
    api_transport_override: Option<Arc<dyn eliv_workflow::ApiHttpTransport>>,
}

impl Default for WorkflowCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl WorkflowCoordinator {
    pub fn new() -> Self {
        let http = build_http_client(180).ok();
        Self {
            limiter: BackendLimiter::new(),
            http,
            pty_waiters: Arc::new(Mutex::new(HashMap::new())),
            #[cfg(test)]
            api_transport_override: None,
        }
    }

    #[cfg(test)]
    pub fn with_api_transport(
        mut self,
        transport: Arc<dyn eliv_workflow::ApiHttpTransport>,
    ) -> Self {
        self.api_transport_override = Some(transport);
        self
    }

    fn direct_api_client(&self) -> Result<DirectApiClient, String> {
        #[cfg(test)]
        if let Some(ref transport) = self.api_transport_override {
            return Ok(DirectApiClient::from_transport(Arc::clone(transport)));
        }
        Ok(DirectApiClient::from_client(self.http_client()?))
    }

    pub fn limiter(&self) -> BackendLimiter {
        self.limiter.clone()
    }

    fn http_client(&self) -> Result<reqwest::Client, String> {
        if let Some(ref c) = self.http {
            return Ok(c.clone());
        }
        build_http_client(180).map_err(|e| e.to_string())
    }

    fn register_pty_waiter(&self, session_id: String) -> oneshot::Receiver<WorkflowPtyCompletion> {
        let (tx, rx) = oneshot::channel();
        self.pty_waiters
            .lock()
            .expect("workflow pty waiters mutex poisoned")
            .insert(session_id, tx);
        rx
    }

    fn clear_pty_waiter(&self, session_id: &str) {
        self.pty_waiters
            .lock()
            .expect("workflow pty waiters mutex poisoned")
            .remove(session_id);
    }

    /// Notifies a waiting `local_pty` workflow step when a `SessionKind::Workflow` session finishes its turn.
    pub async fn on_session_hook(
        &self,
        state: &Arc<AppState>,
        session: &SessionRecord,
        norm: &NormalizedHookEvent,
    ) {
        if session.kind != SessionKind::Workflow {
            return;
        }
        if let Some(TurnHookEvent::TurnEnd {
            last_assistant_message,
            error,
            ..
        }) = &norm.turn_event
        {
            let reply = if let Some(msg) = last_assistant_message
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(msg.to_string())
            } else {
                let sess = session.clone();
                let profile = state.profile_config(&session.profile_name);
                tokio::task::spawn_blocking(move || {
                    eliv_providers::extract_last_assistant_reply(&sess, profile.as_ref())
                })
                .await
                .ok()
                .flatten()
            };
            let tx = self
                .pty_waiters
                .lock()
                .expect("workflow pty waiters mutex poisoned")
                .remove(&session.id);
            if let Some(tx) = tx {
                let _ = tx.send(WorkflowPtyCompletion::TurnEnded {
                    last_assistant_message: reply,
                    error: error.clone(),
                });
            }
        }
    }

    /// Notifies a waiting `local_pty` workflow step when its underlying PTY exits.
    pub fn on_session_exit(&self, session_id: &str, exit_code: i32) {
        let tx = self
            .pty_waiters
            .lock()
            .expect("workflow pty waiters mutex poisoned")
            .remove(session_id);
        if let Some(tx) = tx {
            let _ = tx.send(WorkflowPtyCompletion::ProcessExited { exit_code });
        }
    }

    /// Starts a new workflow run from a `template_id` or `binding_id`, persisting the immutable
    /// graph snapshot and executing either inline (`wait: true`) or in a background task.
    pub(crate) async fn start_run(
        &self,
        state: Arc<AppState>,
        req: StartRunRequest,
    ) -> Result<WorkflowRunRecord, ApiError> {
        let binding: Option<ProjectWorkflowRecord> = match req.binding_id.as_deref() {
            Some(bid) => {
                let rec = state
                    .db
                    .get_project_workflow(bid)
                    .map_err(|e| ApiError::internal(e.to_string()))?
                    .ok_or_else(|| ApiError::not_found(format!("Workflow binding '{bid}' not found")))?;
                Some(rec)
            }
            None => None,
        };

        let template_id = req
            .template_id
            .clone()
            .or_else(|| binding.as_ref().map(|b| b.template_id.clone()))
            .ok_or_else(|| ApiError::bad_request("Either template_id or binding_id is required"))?;

        let template = state
            .db
            .get_workflow_template(&template_id)
            .map_err(|e| ApiError::internal(e.to_string()))?
            .ok_or_else(|| ApiError::not_found(format!("Workflow template '{template_id}' not found")))?;

        let graph = WorkflowGraph::from_json_str(&template.graph_json)
            .map_err(|e| ApiError::bad_request(e.to_string()))?;
        let types = build_live_type_registry(&state);
        let nodes = NodeRegistry::with_builtins();
        let issues = validate_graph(&graph, &types, &nodes);
        if !issues.is_empty() {
            return Err(ApiError::bad_request(format!(
                "Workflow graph invalid ({}): {}",
                issues[0].code, issues[0].message
            )));
        }

        let project_id = req
            .project_id
            .clone()
            .or_else(|| binding.as_ref().and_then(|b| b.project_id.clone()));
        let trigger_kind = if req.dry_run {
            WorkflowTriggerKind::DryRun
        } else {
            req.trigger_kind.unwrap_or(WorkflowTriggerKind::Action)
        };
        let trigger_summary = req
            .trigger_summary
            .unwrap_or_else(|| template.name.clone());

        let run_id = ulid::Ulid::new().to_string();
        let run = state
            .db
            .create_workflow_run(NewWorkflowRun {
                id: run_id.clone(),
                binding_id: binding.as_ref().map(|b| b.id.clone()),
                template_id: template.id.clone(),
                project_id: project_id.clone(),
                trigger_kind,
                trigger_summary,
                trigger_payload: req.trigger_payload.clone(),
                attachments: req.attachments.clone(),
                dry_run: req.dry_run,
                status: WorkflowRunStatus::Queued,
                graph_snapshot: template.graph_json.clone(),
            })
            .map_err(|e| ApiError::internal(e.to_string()))?;

        let _ = state.events_tx.send(ServerEvent::WorkflowRunUpdated {
            run: run.clone(),
        });

        let options = build_run_options(req.dry_run, binding.as_ref(), req.simulations, None);

        if req.wait {
            self.execute_run_to_settle(Arc::clone(&state), run.clone(), graph, options)
                .await;
            let refreshed = state
                .db
                .get_workflow_run(&run_id)
                .map_err(|e| ApiError::internal(e.to_string()))?
                .unwrap_or(run);
            Ok(refreshed)
        } else {
            let coord = self.clone();
            let st = Arc::clone(&state);
            let run_bg = run.clone();
            tokio::spawn(async move {
                coord
                    .execute_run_to_settle(st, run_bg, graph, options)
                    .await;
            });
            Ok(run)
        }
    }

    /// Retries a `failed` workflow run from its failed step, replaying all already-`succeeded`
    /// upstream step checkpoints without re-executing them.
    pub(crate) async fn retry_run(
        &self,
        state: Arc<AppState>,
        run_id: &str,
        wait: bool,
    ) -> Result<WorkflowRunRecord, ApiError> {
        let run = state
            .db
            .get_workflow_run(run_id)
            .map_err(|e| ApiError::internal(e.to_string()))?
            .ok_or_else(|| ApiError::not_found(format!("Workflow run '{run_id}' not found")))?;
        if run.status != WorkflowRunStatus::Failed {
            return Err(ApiError::conflict(format!(
                "Only failed runs can be retried (current status: {})",
                run.status.as_str()
            )));
        }
        let graph = WorkflowGraph::from_json_str(&run.graph_snapshot)
            .map_err(|e| ApiError::bad_request(e.to_string()))?;
        let binding = run
            .binding_id
            .as_deref()
            .and_then(|bid| state.db.get_project_workflow(bid).ok().flatten());
        let options = build_run_options(run.dry_run, binding.as_ref(), BTreeMap::new(), None);

        if wait {
            self.execute_run_to_settle(Arc::clone(&state), run.clone(), graph, options)
                .await;
            let refreshed = state
                .db
                .get_workflow_run(run_id)
                .map_err(|e| ApiError::internal(e.to_string()))?
                .unwrap_or(run);
            Ok(refreshed)
        } else {
            let coord = self.clone();
            let st = Arc::clone(&state);
            let run_bg = run.clone();
            tokio::spawn(async move {
                coord
                    .execute_run_to_settle(st, run_bg, graph, options)
                    .await;
            });
            Ok(run)
        }
    }

    /// Atomically decides a pending approval gate and resumes the paused workflow run.
    pub(crate) async fn decide_and_resume_approval(
        &self,
        state: Arc<AppState>,
        approval_id: &str,
        status: WorkflowApprovalStatus,
        edited_payload: Option<Value>,
        wait: bool,
    ) -> Result<WorkflowApprovalRecord, ApiError> {
        let decided = state
            .db
            .decide_workflow_approval(
                approval_id,
                DecideWorkflowApproval {
                    status,
                    edited_payload: edited_payload.clone(),
                },
            )
            .map_err(|err| match err {
                eliv_core::CoreError::InvalidInput(msg) => ApiError::bad_request(msg),
                other => ApiError::internal(other.to_string()),
            })?
            .ok_or_else(|| {
                ApiError::not_found(format!("Workflow approval '{approval_id}' not found"))
            })?;

        let _ = state.events_tx.send(ServerEvent::WorkflowApprovalUpdated {
            approval: decided.clone(),
        });

        let Some(run) = state
            .db
            .get_workflow_run(&decided.run_id)
            .map_err(|e| ApiError::internal(e.to_string()))?
        else {
            return Ok(decided);
        };
        if run.status != WorkflowRunStatus::WaitingApproval {
            return Ok(decided);
        }
        let Ok(graph) = WorkflowGraph::from_json_str(&run.graph_snapshot) else {
            return Ok(decided);
        };
        let binding = run
            .binding_id
            .as_deref()
            .and_then(|bid| state.db.get_project_workflow(bid).ok().flatten());
        let resumed = ResumedApproval {
            node_id: decided.node_id.clone(),
            approved: status == WorkflowApprovalStatus::Approved,
            edited_payload,
        };
        let options =
            build_run_options(run.dry_run, binding.as_ref(), BTreeMap::new(), Some(resumed));

        if wait {
            self.execute_run_to_settle(Arc::clone(&state), run, graph, options)
                .await;
        } else {
            let coord = self.clone();
            let st = Arc::clone(&state);
            tokio::spawn(async move {
                coord.execute_run_to_settle(st, run, graph, options).await;
            });
        }
        Ok(decided)
    }

    async fn execute_run_to_settle(
        &self,
        state: Arc<AppState>,
        run: WorkflowRunRecord,
        graph: WorkflowGraph,
        options: RunOptions,
    ) {
        let types = build_live_type_registry(&state);
        let engine = WorkflowEngine::new(types, NodeRegistry::with_builtins());
        let runner = ServerStepRunner {
            state: Arc::clone(&state),
            coordinator: self.clone(),
            project_id: run.project_id.clone(),
            attachments: run.attachments.clone(),
        };
        let store = DbCheckpointStore::new(&state.db)
            .with_scope(run.binding_id.clone(), Some(run.template_id.clone()));
        let res = engine
            .run_or_resume(
                &run.id,
                &graph,
                run.trigger_payload.clone(),
                &options,
                &runner,
                &store,
            )
            .await;

        if let Err(err) = res {
            warn!(run_id = %run.id, error = %err, "workflow execution error");
            let _ = state.db.update_workflow_run_status(
                &run.id,
                WorkflowRunStatus::Failed,
                Some(&err.to_string()),
            );
        }

        if let Ok(Some(updated)) = state.db.get_workflow_run(&run.id) {
            if updated.status == WorkflowRunStatus::WaitingApproval
                && let Ok(pending) = state
                    .db
                    .list_workflow_approvals(Some(WorkflowApprovalStatus::Pending))
            {
                for appr in pending.into_iter().filter(|a| a.run_id == run.id) {
                    let _ = state
                        .events_tx
                        .send(ServerEvent::WorkflowApprovalUpdated { approval: appr });
                }
            }
            let _ = state
                .events_tx
                .send(ServerEvent::WorkflowRunUpdated { run: updated });
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct StartRunRequest {
    pub template_id: Option<String>,
    pub binding_id: Option<String>,
    pub project_id: Option<String>,
    pub trigger_kind: Option<WorkflowTriggerKind>,
    pub trigger_summary: Option<String>,
    #[serde(default = "default_empty_obj")]
    pub trigger_payload: Value,
    #[serde(default)]
    pub attachments: Vec<String>,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub simulations: BTreeMap<String, SimulatedOutcome>,
    #[serde(default)]
    pub wait: bool,
}

fn default_empty_obj() -> Value {
    Value::Object(serde_json::Map::new())
}

fn build_run_options(
    dry_run: bool,
    binding: Option<&ProjectWorkflowRecord>,
    simulations: BTreeMap<String, SimulatedOutcome>,
    resumed_approval: Option<ResumedApproval>,
) -> RunOptions {
    let mut autonomy = BTreeMap::new();
    let mut limits = ExecutionLimits::default();
    let mut params = Value::Object(serde_json::Map::new());

    if let Some(b) = binding {
        params = b.params.clone();
        if let Some(map) = b.autonomy.as_object() {
            for (node_id, val) in map {
                if let Some(req_appr) = val.as_bool() {
                    autonomy.insert(node_id.clone(), req_appr);
                }
            }
        }
        if let Some(mt) = b.params.get("max_turns").and_then(Value::as_u64) {
            limits.max_turns = mt as u32;
        }
        if let Some(ts) = b.params.get("timeout_secs").and_then(Value::as_u64) {
            limits.step_timeout_secs = ts;
        }
        if let Some(cap) = b.params.get("daily_spend_cap_cents").and_then(Value::as_u64) {
            limits.daily_spend_cap_cents = cap;
        }
    }

    RunOptions {
        dry_run,
        limits,
        params,
        autonomy,
        simulations,
        resumed_approval,
    }
}

// ---------------------------------------------------------------------------
// ServerStepRunner (Direct API, Local PTY, Handoff, GitHub PR, Command, HTTP, Notify)
// ---------------------------------------------------------------------------

struct ServerStepRunner {
    state: Arc<AppState>,
    coordinator: WorkflowCoordinator,
    project_id: Option<String>,
    attachments: Vec<String>,
}

impl StepRunner for ServerStepRunner {
    fn execute(&self, ctx: StepContext) -> BoxFuture<'_, StepOutcome> {
        Box::pin(async move {
            match ctx.node_kind.as_str() {
                "agent" => self.run_agent_step(&ctx).await,
                "session.handoff" => self.run_session_handoff(&ctx).await,
                "github.pr.list" => self.run_github_pr_list(&ctx).await,
                "github.pr.review" => {
                    let verdict = ctx
                        .inputs
                        .get("verdict")
                        .and_then(Value::as_str)
                        .unwrap_or("comment")
                        .trim()
                        .to_ascii_lowercase();
                    self.run_github_pr_op(&ctx, &verdict).await
                }
                "github.pr.comment" => self.run_github_pr_op(&ctx, "comment").await,
                "github.pr.label" => self.run_github_pr_op(&ctx, "add_label").await,
                "action.github_pr" => {
                    let op = ctx
                        .inputs
                        .get("operation")
                        .and_then(Value::as_str)
                        .unwrap_or("comment")
                        .trim()
                        .to_ascii_lowercase();
                    let normalized = if op == "label" { "add_label" } else { op.as_str() };
                    self.run_github_pr_op(&ctx, normalized).await
                }
                "action.command" => self.run_command_action(&ctx).await,
                "action.http" => self.run_http_action(&ctx).await,
                "notify.eliv" => self.run_notify_action(&ctx),
                other => StepOutcome::Failed {
                    error: format!("Unsupported workflow step kind '{other}'"),
                    trace: None,
                },
            }
        })
    }
}

impl ServerStepRunner {
    async fn run_agent_step(&self, ctx: &StepContext) -> StepOutcome {
        let runner_kind = ctx
            .inputs
            .get("runner")
            .and_then(Value::as_str)
            .unwrap_or("direct_api");
        match runner_kind {
            "direct_api" => self.run_direct_api_agent_step(ctx).await,
            "local_pty" => self.run_local_pty_agent_step(ctx).await,
            other => StepOutcome::Failed {
                error: format!("Unknown agent runner '{other}' (expected 'direct_api' or 'local_pty')"),
                trace: None,
            },
        }
    }

    async fn run_direct_api_agent_step(&self, ctx: &StepContext) -> StepOutcome {
        let backend = match self.resolve_backend(ctx) {
            Ok(b) => b,
            Err(msg) => return StepOutcome::Failed { error: msg, trace: None },
        };

        let mut scrubber = SecretScrubber::new();
        let api_key = match backend.secret_ref.clone() {
            Some(secret_ref) => {
                let secrets = self.state.secrets.clone();
                let resolved = tokio::task::spawn_blocking(move || {
                    let mut sc = SecretScrubber::new();
                    secrets.resolve_ref(&secret_ref, &mut sc)
                })
                .await;
                match resolved {
                    Ok(Ok(val)) => {
                        scrubber.add_secret(val.clone());
                        Some(val)
                    }
                    Ok(Err(err)) => {
                        return StepOutcome::Failed {
                            error: format!("Failed to resolve backend credential: {err}"),
                            trace: None,
                        };
                    }
                    Err(e) => {
                        return StepOutcome::Failed {
                            error: format!("Secret resolution task failed: {e}"),
                            trace: None,
                        };
                    }
                }
            }
            None => None,
        };

        let _permit = self
            .coordinator
            .limiter
            .acquire(&backend.id, backend.max_concurrent)
            .await;

        let client = match self.coordinator.direct_api_client() {
            Ok(c) => c,
            Err(err) => return StepOutcome::Failed { error: err, trace: None },
        };
        let workspace = self.resolve_workspace_scope();
        let saved_tools = self.state.db.list_workflow_tools().unwrap_or_default();
        let day_start = start_of_utc_day_ms();
        let spent_today_cents = self
            .state
            .db
            .workflow_spend_cents_since(day_start)
            .unwrap_or(0);

        let secrets_for_tools = self.state.secrets.clone();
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
            run_attachments: self.attachments.clone(),
            spent_today_cents,
            secret_renderer: Some(secret_renderer),
        };
        run_direct_api_agent(ctx, env, scrubber).await
    }

    async fn run_local_pty_agent_step(&self, ctx: &StepContext) -> StepOutcome {
        let project = match self.resolve_project(ctx) {
            Ok(p) => p,
            Err(err) => return StepOutcome::Failed { error: err, trace: None },
        };
        let (profile_name, profile) = match self.resolve_local_pty_profile(ctx) {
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
        let project_launch = self.state.project_launch_of(&project);
        if let Err(err) = project_launch.check_shim(&profile, &format!("Profile '{profile_name}'")) {
            return StepOutcome::Failed { error: err, trace: None };
        }

        let exit_ports = parse_exit_ports(&ctx.inputs);
        let output_dir = self.state.data_dir.join("workflow-step-outputs");
        let _ = std::fs::create_dir_all(&output_dir);
        let output_file = output_dir.join(format!("{}-{}.json", ctx.run_id, ulid::Ulid::new()));

        let attachments = self.collect_attachments(ctx);
        let prompt = build_local_pty_prompt(ctx, &exit_ports, &attachments, &output_file);
        let session_id = ulid::Ulid::new().to_string();
        let cwd = normalize_path(Path::new(&project.root_path));
        let title = format!("Workflow: {}", ctx.label);

        if let Err(err) = self.state.db.create_session(NewSession {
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
            eliv_url: &self.state.eliv_url,
            data_dir: &self.state.data_dir,
            eliv_exe: self.state.eliv_exe.as_deref(),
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
            let _ = self
                .state
                .db
                .update_session_native(&session_id, Some(native_id), None);
        }

        let waiter = self.coordinator.register_pty_waiter(session_id.clone());
        if let Err(err) =
            self.state
                .spawn_session_pty(session_id.clone(), profile.harness, &spec, 120, 36)
        {
            self.coordinator.clear_pty_waiter(&session_id);
            let _ = self.state.db.update_session_status(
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
                    self.coordinator.clear_pty_waiter(&session_id);
                    self.state.pty.kill(&session_id);
                    let _ = std::fs::remove_file(&output_file);
                    let _ = self.state.db.update_session_status(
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

        // Stop the ephemeral workflow PTY now that its turn settled; session record & transcript stay inspectable.
        self.state.pty.kill(&session_id);
        let _ = self.state.db.update_session_status(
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
                let sess = self.state.db.get_session(&session_id).ok().flatten();
                let reply = if let Some(sess) = sess {
                    let prof = self.state.profile_config(&sess.profile_name);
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
            None => (None, Some("local_pty worker waiter dropped unexpectedly".to_string())),
        };

        if let Some(err) = exit_err
            && file_content.is_none()
        {
            return StepOutcome::Failed {
                error: err,
                trace: Some(json!({ "session_id": session_id })),
            };
        }

        let (port, payload, summary) = match parse_local_pty_outcome(
            file_content.as_deref(),
            reply_text.as_deref(),
            &exit_ports,
        ) {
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

    async fn run_session_handoff(&self, ctx: &StepContext) -> StepOutcome {
        let project = match self.resolve_project(ctx) {
            Ok(p) => p,
            Err(err) => return StepOutcome::Failed { error: err, trace: None },
        };
        let profile_name = match self.resolve_handoff_profile(ctx, &project) {
            Ok(name) => name,
            Err(err) => return StepOutcome::Failed { error: err, trace: None },
        };

        let title = ctx
            .inputs
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| Some(ctx.label.clone()));

        let brief = ctx
            .inputs
            .get("brief")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();

        let attachments = self.collect_attachments(ctx);
        let prompt = format_handoff_prompt(&brief, &attachments);

        let req = CreateSessionReq {
            project_id: project.id.clone(),
            profile: profile_name.clone(),
            title,
            cwd: None,
            model: None,
            effort: None,
            prompt,
            draft_id: None,
            cols: Some(120),
            rows: Some(36),
        };

        match spawn_interactive_session(&self.state, req).await {
            Ok(view) => {
                let sid = view.session.id.clone();
                let _ = self
                    .state
                    .db
                    .set_workflow_run_handoff_session(&ctx.run_id, &sid);
                StepOutcome::Completed {
                    selected_ports: vec!["out".to_string()],
                    output: json!({
                        "session_id": sid,
                        "project_id": view.session.project_id,
                        "profile": view.session.profile_name,
                        "title": view.session.title,
                    }),
                    trace: Some(json!({
                        "handoff_session_id": sid,
                        "profile": profile_name,
                        "attachments": attachments,
                    })),
                    turns_used: 0,
                    input_tokens: 0,
                    output_tokens: 0,
                    est_cost_cents: 0,
                    session_id: Some(sid),
                }
            }
            Err(err) => StepOutcome::Failed {
                error: format!("Session handoff failed: {}", err.message),
                trace: None,
            },
        }
    }

    async fn run_github_pr_list(&self, ctx: &StepContext) -> StepOutcome {
        let repo = ctx
            .inputs
            .get("repo")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| self.resolve_project_github_slug());
        let Some(repo) = repo.filter(|r| !r.is_empty()) else {
            return StepOutcome::ok(
                vec!["error".to_string()],
                json!({
                    "prs": [],
                    "count": 0,
                    "error": "github.pr.list requires a target repository (`owner/repo`) or project with a GitHub remote"
                }),
            );
        };
        let base_branch = ctx
            .inputs
            .get("base_branch")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let ignore_drafts = ctx
            .inputs
            .get("ignore_drafts")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let limit = ctx
            .inputs
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(20)
            .clamp(1, 50) as usize;

        let repo_task = repo.clone();
        let fetched = tokio::task::spawn_blocking(move || {
            crate::workflow_triggers::fetch_open_prs_with_files(&repo_task, limit)
        })
        .await;

        match fetched {
            Ok(Some(prs)) => {
                let items: Vec<Value> = prs
                    .into_iter()
                    .filter(|pr| !(ignore_drafts && pr.is_draft))
                    .filter(|pr| {
                        base_branch
                            .as_deref()
                            .is_none_or(|b| pr.base_ref_name.eq_ignore_ascii_case(b))
                    })
                    .map(|pr| {
                        let dedup_key = format!("pr:{}#{}@{}", repo, pr.number, pr.head_ref_oid);
                        json!({
                            "dedup_key": dedup_key,
                            "repo": repo,
                            "number": pr.number,
                            "title": pr.title,
                            "url": pr.url,
                            "is_draft": pr.is_draft,
                            "head_sha": pr.head_ref_oid,
                            "head_branch": pr.head_ref_name,
                            "base_branch": pr.base_ref_name,
                            "author": pr.author,
                            "updated_at": pr.updated_at,
                            "files": pr.files,
                        })
                    })
                    .collect();
                let count = items.len();
                StepOutcome::ok(
                    vec!["out".to_string()],
                    json!({
                        "repo": repo,
                        "prs": items,
                        "count": count,
                    }),
                )
            }
            Ok(None) => StepOutcome::ok(
                vec!["error".to_string()],
                json!({
                    "repo": repo,
                    "prs": [],
                    "count": 0,
                    "error": format!("Failed to fetch open PRs for '{repo}' via gh api graphql")
                }),
            ),
            Err(join_err) => StepOutcome::Failed {
                error: format!("GitHub PR list task failed: {join_err}"),
                trace: None,
            },
        }
    }

    async fn run_github_pr_op(&self, ctx: &StepContext, operation: &str) -> StepOutcome {
        let operation = operation.to_string();
        let repo = ctx
            .inputs
            .get("repo")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                ctx.trigger_payload
                    .get("repo")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .or_else(|| self.resolve_project_github_slug());
        let Some(repo) = repo.filter(|r| !r.is_empty()) else {
            return StepOutcome::Failed {
                error: "action.github_pr requires a target repository (`owner/repo`)".to_string(),
                trace: None,
            };
        };

        let pr_number = extract_pr_number(&ctx.inputs)
            .or_else(|| extract_pr_number(&ctx.trigger_payload));
        let Some(pr_number) = pr_number else {
            return StepOutcome::Failed {
                error: "action.github_pr requires a valid positive PR number".to_string(),
                trace: None,
            };
        };

        let body = ctx
            .inputs
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let comments = ctx
            .inputs
            .get("comments")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let label = ctx
            .inputs
            .get("label")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| body.trim().to_string());

        let op_clone = operation.clone();
        let repo_clone = repo.clone();
        let run_res = tokio::task::spawn_blocking(move || {
            execute_gh_pr_action(&op_clone, &repo_clone, pr_number, &body, &comments, &label)
        })
        .await;

        match run_res {
            Ok(Ok(stdout)) => StepOutcome::ok(
                vec!["out".to_string()],
                json!({
                    "ok": true,
                    "operation": operation,
                    "repo": repo,
                    "pr_number": pr_number,
                    "result": stdout,
                }),
            ),
            Ok(Err(err_msg)) => StepOutcome::ok(
                vec!["error".to_string()],
                json!({
                    "ok": false,
                    "operation": operation,
                    "repo": repo,
                    "pr_number": pr_number,
                    "result": { "error": err_msg },
                }),
            ),
            Err(join_err) => StepOutcome::Failed {
                error: format!("GitHub PR action task failed: {join_err}"),
                trace: None,
            },
        }
    }

    async fn run_command_action(&self, ctx: &StepContext) -> StepOutcome {
        let raw_cmd = ctx
            .inputs
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if raw_cmd.is_empty() {
            return StepOutcome::Failed {
                error: "action.command requires a non-empty command".to_string(),
                trace: None,
            };
        }

        let project = self.resolve_project(ctx).ok();
        let cwd_sub = ctx
            .inputs
            .get("cwd")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let work_dir = match (&project, cwd_sub) {
            (Some(p), Some(sub)) => {
                let sub_path = PathBuf::from(&sub);
                if sub_path.is_absolute() {
                    sub_path
                } else {
                    Path::new(&p.root_path).join(sub_path)
                }
            }
            (Some(p), None) => PathBuf::from(&p.root_path),
            (None, Some(sub)) => PathBuf::from(sub),
            (None, None) => std::env::current_dir().unwrap_or_else(|_| self.state.data_dir.clone()),
        };
        if !work_dir.is_dir() {
            return StepOutcome::Failed {
                error: format!("Working directory does not exist: {}", work_dir.display()),
                trace: None,
            };
        }
        let project_env: BTreeMap<String, String> = project
            .as_ref()
            .map(|p| self.state.project_launch_of(p).env)
            .unwrap_or_default();

        let timeout_secs = if ctx.limits.step_timeout_secs == 0 {
            DEFAULT_CMD_TIMEOUT_SECS
        } else {
            ctx.limits.step_timeout_secs
        };
        let secrets = self.state.secrets.clone();

        let result = tokio::task::spawn_blocking(move || {
            let mut scrubber = SecretScrubber::new();
            let rendered_cmd = secrets
                .render_string_with_secrets(&raw_cmd, &mut scrubber)
                .map_err(|e| e.to_string())?;
            run_shell_command_bounded(
                &rendered_cmd,
                &work_dir,
                &project_env,
                Duration::from_secs(timeout_secs),
                &scrubber,
            )
        })
        .await;

        match result {
            Ok(Ok((exit_code, stdout, stderr))) => {
                let ok = exit_code == 0;
                let port = if ok { "pass" } else { "fail" };
                let combined = if stderr.is_empty() {
                    stdout.clone()
                } else if stdout.is_empty() {
                    stderr.clone()
                } else {
                    format!("{stdout}\n{stderr}")
                };
                StepOutcome::ok(
                    vec![port.to_string()],
                    json!({
                        "ok": ok,
                        "exit_code": exit_code,
                        "stdout": combined,
                        "stderr": stderr,
                    }),
                )
            }
            Ok(Err(err)) => StepOutcome::Failed { error: err, trace: None },
            Err(e) => StepOutcome::Failed {
                error: format!("Command action task failed: {e}"),
                trace: None,
            },
        }
    }

    fn resolve_project(&self, ctx: &StepContext) -> Result<ProjectRecord, String> {
        let requested = ctx
            .inputs
            .get("project")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(pid_or_name) = requested {
            if let Ok(Some(proj)) = self.state.db.get_project(pid_or_name) {
                return Ok(proj);
            }
            if let Ok(all) = self.state.db.list_projects(false)
                && let Some(found) = all
                    .into_iter()
                    .find(|p| p.name.eq_ignore_ascii_case(pid_or_name))
            {
                return Ok(found);
            }
            return Err(format!("Project '{pid_or_name}' not found"));
        }
        if let Some(ref pid) = self.project_id
            && let Ok(Some(proj)) = self.state.db.get_project(pid)
        {
            return Ok(proj);
        }
        let all = self.state.db.list_projects(false).unwrap_or_default();
        if all.len() == 1 {
            return Ok(all.into_iter().next().expect("len == 1"));
        }
        Err("Workflow step requires a project (select a project on the run or node)".to_string())
    }

    fn resolve_handoff_profile(
        &self,
        ctx: &StepContext,
        project: &ProjectRecord,
    ) -> Result<String, String> {
        let profiles = self.state.profiles_map();
        if let Some(req_prof) = ctx
            .inputs
            .get("profile")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if profiles.contains_key(req_prof) {
                return Ok(req_prof.to_string());
            }
            return Err(format!("Unknown profile '{req_prof}' for session handoff"));
        }
        if let Some(req_harness) = ctx
            .inputs
            .get("harness")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(HarnessKind::parse)
        {
            if let Some(def) = project.default_profile.as_deref()
                && profiles.get(def).is_some_and(|p| p.harness == req_harness)
            {
                return Ok(def.to_string());
            }
            if let Some((name, _)) = profiles.iter().find(|(_, p)| p.harness == req_harness) {
                return Ok(name.clone());
            }
            return Err(format!(
                "No configured profile found for harness '{}'",
                req_harness.as_str()
            ));
        }
        if let Some(def) = project.default_profile.as_deref()
            && profiles.contains_key(def)
        {
            return Ok(def.to_string());
        }
        profiles
            .iter()
            .find(|(_, p)| p.harness != HarnessKind::Shell)
            .map(|(name, _)| name.clone())
            .ok_or_else(|| "No interactive harness profile configured".to_string())
    }

    fn resolve_local_pty_profile(
        &self,
        ctx: &StepContext,
    ) -> Result<(String, ProfileConfig), String> {
        let profiles = self.state.profiles_map();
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

    fn resolve_project_github_slug(&self) -> Option<String> {
        let pid = self.project_id.as_deref()?;
        let proj = self.state.db.get_project(pid).ok().flatten()?;
        let (slug, _) = eliv_core::workspace::repo_git_identity(Path::new(&proj.root_path));
        slug
    }

    fn collect_attachments(&self, ctx: &StepContext) -> Vec<String> {
        let mut list = self.attachments.clone();
        if let Some(arr) = ctx.inputs.get("files").and_then(Value::as_array) {
            for item in arr {
                if let Some(p) = item.as_str().map(str::trim).filter(|s| !s.is_empty())
                    && !list.iter().any(|existing| existing == p)
                {
                    list.push(p.to_string());
                }
            }
        }
        list
    }

    fn resolve_backend(&self, ctx: &StepContext) -> Result<ApiBackendRecord, String> {
        let requested = ctx
            .inputs
            .get("backend")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(name_or_id) = requested {
            if let Ok(Some(by_name)) = self.state.db.get_api_backend_by_name(name_or_id) {
                return Ok(by_name);
            }
            if let Ok(Some(by_id)) = self.state.db.get_api_backend(name_or_id) {
                return Ok(by_id);
            }
            return Err(format!("API backend '{name_or_id}' not found"));
        }
        let all = self
            .state
            .db
            .list_api_backends()
            .map_err(|e| e.to_string())?;
        if all.len() == 1 {
            return Ok(all.into_iter().next().expect("len == 1"));
        }
        Err("Agent node must specify a configured API backend name".to_string())
    }

    fn resolve_workspace_scope(&self) -> Option<WorkspaceToolScope> {
        let pid = self.project_id.as_deref()?;
        let proj = self.state.db.get_project(pid).ok().flatten()?;
        WorkspaceToolScope::new(Path::new(&proj.root_path)).ok()
    }

    async fn run_http_action(&self, ctx: &StepContext) -> StepOutcome {
        let method_str = ctx
            .inputs
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("GET")
            .to_ascii_uppercase();
        let Ok(method) = reqwest::Method::from_bytes(method_str.as_bytes()) else {
            return StepOutcome::Failed {
                error: format!("Invalid HTTP method '{method_str}'"),
                trace: None,
            };
        };
        let raw_url = ctx
            .inputs
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if raw_url.is_empty() {
            return StepOutcome::Failed {
                error: "action.http requires a non-empty url".to_string(),
                trace: None,
            };
        }

        let headers_map: Vec<(String, String)> = ctx
            .inputs
            .get("headers")
            .and_then(Value::as_object)
            .map(|obj| {
                obj.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                    .collect()
            })
            .unwrap_or_default();

        let secrets = self.state.secrets.clone();
        let resolved = tokio::task::spawn_blocking(move || {
            let mut scrubber = SecretScrubber::new();
            let url = secrets
                .render_string_with_secrets(&raw_url, &mut scrubber)
                .map_err(|e| e.to_string())?;
            let mut hdrs = Vec::with_capacity(headers_map.len());
            for (k, v) in headers_map {
                let rv = secrets
                    .render_string_with_secrets(&v, &mut scrubber)
                    .map_err(|e| e.to_string())?;
                hdrs.push((k, rv));
            }
            Ok::<_, String>((url, hdrs, scrubber))
        })
        .await;

        let (url, hdrs, scrubber) = match resolved {
            Ok(Ok(tuple)) => tuple,
            Ok(Err(e)) => return StepOutcome::Failed { error: e, trace: None },
            Err(e) => {
                return StepOutcome::Failed {
                    error: format!("Secret resolution failed: {e}"),
                    trace: None,
                };
            }
        };

        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return StepOutcome::Failed {
                error: "action.http URL must start with http:// or https://".to_string(),
                trace: None,
            };
        }

        let http = match self.coordinator.http_client() {
            Ok(c) => c,
            Err(e) => return StepOutcome::Failed { error: e, trace: None },
        };
        let mut req = http.request(method.clone(), &url);
        for (k, v) in hdrs {
            req = req.header(k, v);
        }
        if method != reqwest::Method::GET
            && method != reqwest::Method::HEAD
            && let Some(body) = ctx.inputs.get("body")
            && !body.is_null()
        {
            if let Some(s) = body.as_str() {
                req = req.body(s.to_string());
            } else {
                req = req.json(body);
            }
        }

        match req.send().await {
            Ok(resp) => {
                let status = resp.status();
                let bytes = resp.bytes().await.unwrap_or_default();
                let slice = &bytes[..bytes.len().min(HTTP_ACTION_MAX_BODY_BYTES)];
                let raw_body = scrubber.scrub_str(&String::from_utf8_lossy(slice));
                let parsed_body = serde_json::from_str::<Value>(&raw_body)
                    .unwrap_or(Value::String(raw_body));
                let ok = status.is_success();
                let port = if ok { "ok_flow" } else { "error" };
                StepOutcome::ok(
                    vec![port.to_string()],
                    json!({
                        "ok": ok,
                        "status": status.as_u16(),
                        "body": parsed_body
                    }),
                )
            }
            Err(err) => StepOutcome::ok(
                vec!["error".to_string()],
                json!({
                    "ok": false,
                    "status": 0,
                    "body": scrubber.scrub_str(&err.to_string())
                }),
            ),
        }
    }

    fn run_notify_action(&self, ctx: &StepContext) -> StepOutcome {
        let title = ctx
            .inputs
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(&ctx.label)
            .to_string();
        let message = ctx
            .inputs
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let tone = ctx
            .inputs
            .get("tone")
            .and_then(Value::as_str)
            .unwrap_or("info")
            .to_string();
        let _ = self.state.events_tx.send(ServerEvent::WorkflowNotification {
            run_id: ctx.run_id.clone(),
            title: title.clone(),
            message: message.clone(),
            tone: tone.clone(),
        });
        StepOutcome::ok(
            vec!["out".to_string()],
            json!({ "title": title, "message": message, "tone": tone }),
        )
    }
}

// ---------------------------------------------------------------------------
// Helpers for handoff, local_pty outcome parsing, gh PR writes, & shell actions
// ---------------------------------------------------------------------------

pub(crate) fn format_handoff_prompt(brief: &str, attachments: &[String]) -> Option<String> {
    let mut sections = Vec::new();
    if !brief.trim().is_empty() {
        sections.push(brief.trim().to_string());
    }
    if !attachments.is_empty() {
        let mut att_lines = vec!["Attached files:".to_string()];
        for path in attachments {
            att_lines.push(format!("- {path}"));
        }
        sections.push(att_lines.join("\n"));
    }
    if sections.is_empty() {
        None
    } else {
        Some(sections.join("\n\n"))
    }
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
    Err("local_pty worker produced neither $ELIV_STEP_OUTPUT_PATH nor an assistant reply".to_string())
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

fn extract_pr_number(val: &Value) -> Option<u64> {
    for key in ["pr_number", "number"] {
        if let Some(v) = val.get(key) {
            if let Some(n) = v.as_u64().filter(|&n| n > 0) {
                return Some(n);
            }
            if let Some(s) = v.as_str()
                && let Ok(n) = s.trim().parse::<u64>()
                && n > 0
            {
                return Some(n);
            }
        }
    }
    None
}

fn execute_gh_pr_action(
    operation: &str,
    repo: &str,
    pr_number: u64,
    body: &str,
    comments: &[Value],
    label: &str,
) -> Result<Value, String> {
    let pr_str = pr_number.to_string();
    let mut cmd = Command::new("gh");
    cmd.env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1")
        .env_remove("ELIV_UI_TOKEN")
        .env_remove("ELIV_SHUTDOWN_TOKEN")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut stdin_payload: Option<String> = None;
    match operation {
        "comment" if comments.is_empty() => {
            cmd.args(["pr", "comment", &pr_str, "--repo", repo, "--body", body])
                .stdin(Stdio::null());
        }
        "approve" if comments.is_empty() => {
            let mut args = vec!["pr", "review", &pr_str, "--repo", repo, "--approve"];
            if !body.trim().is_empty() {
                args.push("--body");
                args.push(body);
            }
            cmd.args(args).stdin(Stdio::null());
        }
        "request_changes" if comments.is_empty() => {
            cmd.args([
                "pr",
                "review",
                &pr_str,
                "--repo",
                repo,
                "--request-changes",
                "--body",
                body,
            ])
            .stdin(Stdio::null());
        }
        "approve" | "request_changes" | "comment" => {
            let event = match operation {
                "approve" => "APPROVE",
                "request_changes" => "REQUEST_CHANGES",
                _ => "COMMENT",
            };
            let endpoint = format!("repos/{repo}/pulls/{pr_number}/reviews");
            cmd.args(["api", &endpoint, "-X", "POST", "--input", "-"])
                .stdin(Stdio::piped());
            stdin_payload = Some(
                json!({
                    "event": event,
                    "body": body,
                    "comments": comments,
                })
                .to_string(),
            );
        }
        "add_label" => {
            if label.is_empty() {
                return Err("add_label operation requires a non-empty label".to_string());
            }
            cmd.args(["pr", "edit", &pr_str, "--repo", repo, "--add-label", label])
                .stdin(Stdio::null());
        }
        other => {
            return Err(format!("Unsupported action.github_pr operation '{other}'"));
        }
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn `gh`: {e}"))?;
    if let Some(payload) = stdin_payload
        && let Some(mut stdin) = child.stdin.take()
    {
        let _ = stdin.write_all(payload.as_bytes());
    }

    let deadline = Instant::now() + GH_ACTION_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut out_bytes = Vec::new();
                let mut err_bytes = Vec::new();
                if let Some(out) = child.stdout.take() {
                    let _ = out.take(CMD_ACTION_MAX_OUTPUT_BYTES as u64).read_to_end(&mut out_bytes);
                }
                if let Some(err) = child.stderr.take() {
                    let _ = err.take(CMD_ACTION_MAX_OUTPUT_BYTES as u64).read_to_end(&mut err_bytes);
                }
                let stdout = String::from_utf8_lossy(&out_bytes).trim().to_string();
                let stderr = String::from_utf8_lossy(&err_bytes).trim().to_string();
                if status.success() {
                    return Ok(serde_json::from_str(&stdout).unwrap_or(Value::String(stdout)));
                }
                return Err(if stderr.is_empty() { stdout } else { stderr });
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("gh command timed out after 20s".to_string());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(format!("Failed waiting on `gh`: {e}")),
        }
    }
}

fn run_shell_command_bounded(
    command: &str,
    work_dir: &Path,
    extra_env: &BTreeMap<String, String>,
    timeout: Duration,
    scrubber: &SecretScrubber,
) -> Result<(i32, String, String), String> {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut c = Command::new("cmd.exe");
        c.args(["/C", command]).creation_flags(CREATE_NO_WINDOW);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new("sh");
        c.args(["-c", command]);
        c
    };

    cmd.current_dir(work_dir)
        .env_remove("ELIV_UI_TOKEN")
        .env_remove("ELIV_SHUTDOWN_TOKEN")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in extra_env {
        cmd.env(k, v);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn command: {e}"))?;
    let stdout_handle = child.stdout.take().map(|r| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = r.take(CMD_ACTION_MAX_OUTPUT_BYTES as u64).read_to_end(&mut buf);
            buf
        })
    });
    let stderr_handle = child.stderr.take().map(|r| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = r.take(CMD_ACTION_MAX_OUTPUT_BYTES as u64).read_to_end(&mut buf);
            buf
        })
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("Command timed out after {}s", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(e) => return Err(format!("Command wait failed: {e}")),
        }
    };

    let out_bytes = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let err_bytes = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stdout = scrubber.scrub_str(&String::from_utf8_lossy(&out_bytes));
    let stderr = scrubber.scrub_str(&String::from_utf8_lossy(&err_bytes));
    Ok((status.code().unwrap_or(-1), stdout, stderr))
}

fn start_of_utc_day_ms() -> i64 {
    let now = now_ms();
    now - now.rem_euclid(MS_PER_DAY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_pty_outcome_parser_supports_file_fenced_json_and_single_port_fallback() {
        let ports = vec![
            ExitPortSpec {
                port: "needs_fix".to_string(),
                label: "Needs Fix".to_string(),
                description: String::new(),
                schema: Some(json!({
                    "type": "object",
                    "required": ["brief"],
                    "properties": { "brief": { "type": "string" } }
                })),
            },
            ExitPortSpec {
                port: "info_only".to_string(),
                label: "Info".to_string(),
                description: String::new(),
                schema: None,
            },
        ];

        // Structured output file takes precedence and validates schema.
        let file_json = r#"{"port":"needs_fix","payload":{"brief":"Fix CSS alignment"},"summary":"Found CSS bug"}"#;
        let (port, payload, summary) =
            parse_local_pty_outcome(Some(file_json), None, &ports).unwrap();
        assert_eq!(port, "needs_fix");
        assert_eq!(payload["brief"], "Fix CSS alignment");
        assert_eq!(summary, "Found CSS bug");

        // Invalid schema on chosen port fails cleanly.
        let bad_json = r#"{"port":"needs_fix","payload":{}}"#;
        assert!(parse_local_pty_outcome(Some(bad_json), None, &ports).is_err());

        // Single-port fallback accepts plain text reply.
        let single = vec![ExitPortSpec {
            port: "done".to_string(),
            label: "Done".to_string(),
            description: String::new(),
            schema: None,
        }];
        let (p2, payload2, _) =
            parse_local_pty_outcome(None, Some("All checks look good."), &single).unwrap();
        assert_eq!(p2, "done");
        assert_eq!(payload2["summary"], "All checks look good.");
    }

    #[test]
    fn handoff_prompt_formats_brief_and_attachment_paths() {
        let prompt = format_handoff_prompt(
            "Fix overlap in top bar",
            &["C:/tmp/screen1.png".to_string()],
        )
        .unwrap();
        assert!(prompt.contains("Fix overlap in top bar"));
        assert!(prompt.contains("Attached files:"));
        assert!(prompt.contains("C:/tmp/screen1.png"));
    }
}
