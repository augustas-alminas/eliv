//! Daemon-side workflow execution coordinator (`WorkflowCoordinator`) bridging `eliv-workflow`
//! to SQLite checkpoints, OS keyring secret resolution, per-backend concurrency semaphores,
//! live WebSocket `workflow.*` events, retry-from-failed-step, approval-gate resumption, and
//! modular per-area [`ServerStepPackRegistry`](crate::workflow_packs::ServerStepPackRegistry)
//! execution.

use crate::routes::ApiError;
use crate::state::AppState;
use crate::workflow_packs::ServerStepPackRegistry;
use crate::workflow_packs::git::{
    ScratchWorktreeHandle, cleanup_orphaned_worktrees_sync, remove_scratch_worktree_sync,
    run_worktrees_dir,
};
use crate::workflows::build_live_type_registry;
use eliv_core::types::{ProjectRecord, ServerEvent, SessionKind, SessionRecord};
use eliv_core::workflows::{
    DecideWorkflowApproval, FinishWorkflowRunStep, NewWorkflowApproval, NewWorkflowRun,
    NewWorkflowRunStep, ProjectWorkflowRecord, SecretScrubber, TriggerCursorState,
    WorkflowApprovalRecord, WorkflowApprovalStatus, WorkflowRunListQuery, WorkflowRunRecord,
    WorkflowRunStatus, WorkflowRunStepRecord, WorkflowStepStatus, WorkflowTriggerKind,
};
use eliv_providers::{NormalizedHookEvent, TurnHookEvent};
use eliv_workflow::{
    ApiClientConfig, BackendLimiter, BoxFuture, DbCheckpointStore, DirectApiClient,
    ExecutionLimits, NodeRegistry, ResumedApproval, RunCheckpointStore, RunOptions,
    SimulatedOutcome, StepContext, StepOutcome, StepRunner, WorkflowEngine, WorkflowGraph,
    build_http_client, validate_graph,
};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{oneshot, watch};
use tracing::{info, warn};

#[derive(Debug, Clone)]
pub(crate) enum WorkflowPtyCompletion {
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
    step_packs: ServerStepPackRegistry,
    pty_waiters: Arc<Mutex<HashMap<String, oneshot::Sender<WorkflowPtyCompletion>>>>,
    active_cancels: Arc<Mutex<HashMap<String, watch::Sender<bool>>>>,
    scratch_worktrees: Arc<Mutex<HashMap<String, Vec<ScratchWorktreeHandle>>>>,
    #[cfg(test)]
    api_transport_override: Option<Arc<dyn eliv_workflow::ApiHttpTransport>>,
    #[cfg(test)]
    managed_poll_interval_override: Option<Duration>,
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
            step_packs: ServerStepPackRegistry::with_builtins(),
            pty_waiters: Arc::new(Mutex::new(HashMap::new())),
            active_cancels: Arc::new(Mutex::new(HashMap::new())),
            scratch_worktrees: Arc::new(Mutex::new(HashMap::new())),
            #[cfg(test)]
            api_transport_override: None,
            #[cfg(test)]
            managed_poll_interval_override: None,
        }
    }

    #[cfg(test)]
    pub fn with_api_transport(
        mut self,
        transport: Arc<dyn eliv_workflow::ApiHttpTransport>,
    ) -> Self {
        self.api_transport_override = Some(transport);
        self.managed_poll_interval_override = Some(Duration::ZERO);
        self
    }

    pub(crate) fn managed_poll_interval_override(&self) -> Option<Duration> {
        #[cfg(test)]
        {
            self.managed_poll_interval_override
        }
        #[cfg(not(test))]
        {
            None
        }
    }

    pub(crate) fn direct_api_client(&self) -> Result<DirectApiClient, String> {
        #[cfg(test)]
        if let Some(ref transport) = self.api_transport_override {
            return Ok(DirectApiClient::from_transport(Arc::clone(transport)));
        }
        Ok(DirectApiClient::from_client(self.http_client()?))
    }

    pub fn limiter(&self) -> BackendLimiter {
        self.limiter.clone()
    }

    pub(crate) fn http_client(&self) -> Result<reqwest::Client, String> {
        if let Some(ref c) = self.http {
            return Ok(c.clone());
        }
        build_http_client(180).map_err(|e| e.to_string())
    }

    pub(crate) fn register_pty_waiter(
        &self,
        session_id: String,
    ) -> oneshot::Receiver<WorkflowPtyCompletion> {
        let (tx, rx) = oneshot::channel();
        self.pty_waiters
            .lock()
            .expect("workflow pty waiters mutex poisoned")
            .insert(session_id, tx);
        rx
    }

    pub(crate) fn clear_pty_waiter(&self, session_id: &str) {
        self.pty_waiters
            .lock()
            .expect("workflow pty waiters mutex poisoned")
            .remove(session_id);
    }

    pub(crate) fn register_scratch_worktree(&self, run_id: &str, handle: ScratchWorktreeHandle) {
        self.scratch_worktrees
            .lock()
            .expect("workflow scratch worktrees mutex poisoned")
            .entry(run_id.to_string())
            .or_default()
            .push(handle);
    }

    pub(crate) async fn cleanup_run_worktrees(
        &self,
        run_id: &str,
        status: WorkflowRunStatus,
    ) {
        if matches!(
            status,
            WorkflowRunStatus::Queued
                | WorkflowRunStatus::Running
                | WorkflowRunStatus::WaitingApproval
        ) {
            return;
        }
        let to_remove: Vec<ScratchWorktreeHandle> = {
            let mut guard = self
                .scratch_worktrees
                .lock()
                .expect("workflow scratch worktrees mutex poisoned");
            let Some(handles) = guard.remove(run_id) else {
                return;
            };
            let mut remove_now = Vec::new();
            let mut keep = Vec::new();
            for h in handles {
                if status == WorkflowRunStatus::Failed && h.keep_on_failure {
                    keep.push(h);
                } else {
                    remove_now.push(h);
                }
            }
            if !keep.is_empty() {
                guard.insert(run_id.to_string(), keep);
            }
            remove_now
        };
        if to_remove.is_empty() {
            return;
        }
        let _ = tokio::task::spawn_blocking(move || {
            for handle in &to_remove {
                remove_scratch_worktree_sync(handle);
            }
        })
        .await;
    }

    /// Sweeps `<data_dir>/workflow-worktrees/` on daemon boot to remove any orphaned scratch
    /// worktrees from terminal or deleted runs while leaving paused/resumable runs untouched.
    pub fn spawn_worktree_orphan_sweep(&self, state: &Arc<AppState>) {
        let st = Arc::clone(state);
        tokio::task::spawn_blocking(move || {
            let removed = cleanup_orphaned_worktrees_sync(&st.data_dir, &st.db);
            if removed > 0 {
                info!(removed, "cleaned up orphaned workflow scratch worktrees on boot");
            }
        });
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
                    .ok_or_else(|| {
                        ApiError::not_found(format!("Workflow binding '{bid}' not found"))
                    })?;
                Some(rec)
            }
            None => None,
        };

        let template_id = req
            .template_id
            .clone()
            .or_else(|| binding.as_ref().map(|b| b.template_id.clone()))
            .ok_or_else(|| {
                ApiError::bad_request("Either template_id or binding_id is required")
            })?;

        let template = state
            .db
            .get_workflow_template(&template_id)
            .map_err(|e| ApiError::internal(e.to_string()))?
            .ok_or_else(|| {
                ApiError::not_found(format!("Workflow template '{template_id}' not found"))
            })?;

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

    /// Cancels an active (`queued`, `running`, or `waiting_approval`) workflow run, signaling any
    /// in-process managed agent polling task to invoke remote cancellation and updating SQLite.
    pub(crate) async fn cancel_run(
        &self,
        state: Arc<AppState>,
        run_id: &str,
    ) -> Result<WorkflowRunRecord, ApiError> {
        let run = state
            .db
            .get_workflow_run(run_id)
            .map_err(|e| ApiError::internal(e.to_string()))?
            .ok_or_else(|| ApiError::not_found(format!("Workflow run '{run_id}' not found")))?;
        if run.status.is_terminal() {
            return Err(ApiError::conflict(format!(
                "Workflow run '{run_id}' is already {}",
                run.status.as_str()
            )));
        }

        // Signal any live execution task first so active managed loops cancel cleanly.
        let signaled_live = {
            let guard = self
                .active_cancels
                .lock()
                .expect("workflow cancels mutex poisoned");
            if let Some(tx) = guard.get(run_id) {
                let _ = tx.send(true);
                true
            } else {
                false
            }
        };

        // Best-effort remote cancellation for any persisted resumable managed step when no
        // in-process loop is actively polling it (or as immediate stop signal).
        if !signaled_live {
            self.cancel_orphaned_managed_steps(&state, run_id).await;
        }

        if let Ok(steps) = state.db.list_workflow_run_steps(run_id) {
            for step in steps {
                if matches!(
                    step.status,
                    WorkflowStepStatus::Running
                        | WorkflowStepStatus::Pending
                        | WorkflowStepStatus::WaitingApproval
                ) {
                    let _ = state.db.finish_workflow_run_step(
                        step.id,
                        FinishWorkflowRunStep {
                            status: Some(WorkflowStepStatus::Cancelled),
                            trace: step.trace,
                            error_message: Some("Workflow run cancelled by user".to_string()),
                            ..Default::default()
                        },
                    );
                }
            }
        }
        if let Ok(approvals) = state
            .db
            .list_workflow_approvals(Some(WorkflowApprovalStatus::Pending))
        {
            for appr in approvals.into_iter().filter(|a| a.run_id == run_id) {
                if let Ok(Some(expired)) = state.db.decide_workflow_approval(
                    &appr.id,
                    DecideWorkflowApproval {
                        status: WorkflowApprovalStatus::Expired,
                        edited_payload: None,
                    },
                ) {
                    let _ = state
                        .events_tx
                        .send(ServerEvent::WorkflowApprovalUpdated { approval: expired });
                }
            }
        }

        let updated = state
            .db
            .update_workflow_run_status(
                run_id,
                WorkflowRunStatus::Cancelled,
                Some("Workflow run cancelled by user"),
            )
            .map_err(|e| ApiError::internal(e.to_string()))?
            .unwrap_or(run);

        self.cleanup_run_worktrees(run_id, WorkflowRunStatus::Cancelled)
            .await;

        let _ = state.events_tx.send(ServerEvent::WorkflowRunUpdated {
            run: updated.clone(),
        });
        Ok(updated)
    }

    /// Scans SQLite on daemon boot for any `running` workflow runs whose active step persisted
    /// a resumable cloud managed session (`managed_resumable: true`) and spawns background resume
    /// tasks so polling continues seamlessly across restarts.
    pub fn spawn_managed_resume_on_boot(&self, state: &Arc<AppState>) {
        let runs = match state.db.list_workflow_runs(&WorkflowRunListQuery {
            status: Some(WorkflowRunStatus::Running),
            limit: Some(100),
            ..Default::default()
        }) {
            Ok(list) => list,
            Err(err) => {
                warn!(error = %err, "failed to scan resumable managed workflow runs on boot");
                return;
            }
        };
        for run in runs {
            let has_resumable = state
                .db
                .list_workflow_run_steps(&run.id)
                .ok()
                .is_some_and(|steps| {
                    steps.iter().any(|s| {
                        s.status == WorkflowStepStatus::Running
                            && s.trace
                                .as_ref()
                                .and_then(|t| t.get("managed_resumable"))
                                .and_then(Value::as_bool)
                                .unwrap_or(false)
                    })
                });
            if !has_resumable {
                continue;
            }
            info!(run_id = %run.id, "resuming cloud managed workflow run after daemon restart");
            let coord = self.clone();
            let st = Arc::clone(state);
            tokio::spawn(async move {
                coord.resume_managed_run(st, run).await;
            });
        }
    }

    pub(crate) async fn resume_managed_run(&self, state: Arc<AppState>, run: WorkflowRunRecord) {
        let Ok(graph) = WorkflowGraph::from_json_str(&run.graph_snapshot) else {
            let _ = state.db.update_workflow_run_status(
                &run.id,
                WorkflowRunStatus::Failed,
                Some("Corrupt graph snapshot while resuming managed run"),
            );
            return;
        };
        let binding = run
            .binding_id
            .as_deref()
            .and_then(|bid| state.db.get_project_workflow(bid).ok().flatten());
        let options = build_run_options(run.dry_run, binding.as_ref(), BTreeMap::new(), None);
        self.execute_run_to_settle(state, run, graph, options).await;
    }

    async fn cancel_orphaned_managed_steps(&self, state: &Arc<AppState>, run_id: &str) {
        let Ok(steps) = state.db.list_workflow_run_steps(run_id) else {
            return;
        };
        let Ok(client) = self.direct_api_client() else {
            return;
        };
        for step in steps {
            if step.status != WorkflowStepStatus::Running {
                continue;
            }
            let Some(ref trace) = step.trace else {
                continue;
            };
            let Some(remote_id) = trace
                .get("remote_id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let Some(backend_id) = trace.get("backend_id").and_then(Value::as_str) else {
                continue;
            };
            let Ok(Some(backend)) = state.db.get_api_backend(backend_id) else {
                continue;
            };
            let mut scrubber = SecretScrubber::new();
            let api_key = match backend.secret_ref.clone() {
                Some(secret_ref) => {
                    let secrets = state.secrets.clone();
                    tokio::task::spawn_blocking(move || {
                        let mut sc = SecretScrubber::new();
                        secrets.resolve_ref(&secret_ref, &mut sc)
                    })
                    .await
                    .ok()
                    .and_then(Result::ok)
                }
                None => None,
            };
            if let Some(ref k) = api_key {
                scrubber.add_secret(k.clone());
            }
            let cfg = ApiClientConfig {
                kind: backend.kind,
                base_url: backend.base_url.clone(),
                api_key,
                timeout_secs: 30,
                provider_config: backend.provider_config.clone(),
            };
            let _ = client.managed_cancel(&cfg, remote_id, &scrubber).await;
        }
    }

    async fn execute_run_to_settle(
        &self,
        state: Arc<AppState>,
        run: WorkflowRunRecord,
        graph: WorkflowGraph,
        options: RunOptions,
    ) {
        let (cancel_tx, cancel_rx) = watch::channel(false);
        {
            self.active_cancels
                .lock()
                .expect("workflow cancels mutex poisoned")
                .insert(run.id.clone(), cancel_tx);
        }

        let types = build_live_type_registry(&state);
        let engine = WorkflowEngine::new(types, NodeRegistry::with_builtins());
        let runner = ServerStepRunner {
            runtime: StepRuntime {
                state: Arc::clone(&state),
                coordinator: self.clone(),
                project_id: run.project_id.clone(),
                attachments: run.attachments.clone(),
                cancel_rx: Some(cancel_rx),
            },
            packs: self.step_packs.clone(),
        };
        let store = BroadcastingCheckpointStore {
            inner: DbCheckpointStore::new(&state.db)
                .with_scope(run.binding_id.clone(), Some(run.template_id.clone())),
            state: &state,
            run_id: &run.id,
        };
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

        {
            self.active_cancels
                .lock()
                .expect("workflow cancels mutex poisoned")
                .remove(&run.id);
        }

        if let Err(err) = res {
            warn!(run_id = %run.id, error = %err, "workflow execution error");
            let _ = state.db.update_workflow_run_status(
                &run.id,
                WorkflowRunStatus::Failed,
                Some(&err.to_string()),
            );
        }

        if let Ok(Some(updated)) = state.db.get_workflow_run(&run.id) {
            self.cleanup_run_worktrees(&run.id, updated.status).await;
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

/// Shared execution context passed to every [`ServerStepPack`](crate::workflow_packs::ServerStepPack).
pub(crate) struct StepRuntime {
    pub(crate) state: Arc<AppState>,
    pub(crate) coordinator: WorkflowCoordinator,
    pub(crate) project_id: Option<String>,
    pub(crate) attachments: Vec<String>,
    pub(crate) cancel_rx: Option<watch::Receiver<bool>>,
}

impl StepRuntime {
    pub(crate) fn resolve_project(&self, ctx: &StepContext) -> Result<ProjectRecord, String> {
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

    pub(crate) fn resolve_project_github_slug(&self) -> Option<String> {
        let pid = self.project_id.as_deref()?;
        let proj = self.state.db.get_project(pid).ok().flatten()?;
        let (slug, _) = eliv_core::workspace::repo_git_identity(Path::new(&proj.root_path));
        slug
    }

    pub(crate) fn collect_attachments(&self, ctx: &StepContext) -> Vec<String> {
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

    /// Resolves and validates an optional directory override input (such as `workspace_dir` or
    /// `cwd`), allowing subdirectories of the bound project root OR any scratch worktree created
    /// for `ctx.run_id` under `<data_dir>/workflow-worktrees/<run_id>/`.
    pub(crate) fn resolve_workspace_dir_override(
        &self,
        ctx: &StepContext,
        input_key: &str,
    ) -> Result<Option<PathBuf>, String> {
        let Some(raw) = ctx
            .inputs
            .get(input_key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return Ok(None);
        };

        let project = self.resolve_project(ctx).ok();
        let raw_path = PathBuf::from(raw);
        let candidate = if raw_path.is_absolute() {
            raw_path
        } else if let Some(ref proj) = project {
            Path::new(&proj.root_path).join(raw_path)
        } else {
            raw_path
        };

        if !candidate.is_dir() {
            return Err(format!(
                "Directory for '{input_key}' does not exist: {}",
                candidate.display()
            ));
        }

        let canon_target = std::fs::canonicalize(&candidate)
            .map_err(|e| format!("Failed to resolve '{input_key}' path: {e}"))?;

        // Allow any scratch worktree owned by this workflow run.
        let run_wt_root = run_worktrees_dir(&self.state.data_dir, &ctx.run_id);
        if run_wt_root.is_dir()
            && let Ok(canon_wt) = std::fs::canonicalize(&run_wt_root)
            && canon_target.starts_with(&canon_wt)
        {
            return Ok(Some(canon_target));
        }

        // Allow subdirectories within the bound project root.
        if let Some(ref proj) = project {
            let canon_proj = std::fs::canonicalize(&proj.root_path)
                .map_err(|e| format!("Failed to resolve project root: {e}"))?;
            if canon_target.starts_with(&canon_proj) {
                return Ok(Some(canon_target));
            }
            return Err(format!(
                "Directory '{}' is outside project '{}' and this run's scratch worktrees",
                candidate.display(),
                proj.name
            ));
        }

        Ok(Some(canon_target))
    }
}

struct BroadcastingCheckpointStore<'a> {
    inner: DbCheckpointStore<'a>,
    state: &'a AppState,
    run_id: &'a str,
}

impl BroadcastingCheckpointStore<'_> {
    fn broadcast_run(&self) {
        if let Ok(Some(run)) = self.state.db.get_workflow_run(self.run_id) {
            let _ = self
                .state
                .events_tx
                .send(ServerEvent::WorkflowRunUpdated { run });
        }
    }
}

impl RunCheckpointStore for BroadcastingCheckpointStore<'_> {
    fn load_steps(&self, run_id: &str) -> Result<Vec<WorkflowRunStepRecord>, String> {
        self.inner.load_steps(run_id)
    }

    fn record_step_start(&self, step: NewWorkflowRunStep) -> Result<i64, String> {
        let id = self.inner.record_step_start(step)?;
        self.broadcast_run();
        Ok(id)
    }

    fn record_step_finish(&self, step_id: i64, finish: FinishWorkflowRunStep) -> Result<(), String> {
        self.inner.record_step_finish(step_id, finish)?;
        self.broadcast_run();
        Ok(())
    }

    fn record_approval(&self, approval: NewWorkflowApproval) -> Result<(), String> {
        self.inner.record_approval(approval)
    }

    fn update_run_status(
        &self,
        run_id: &str,
        status: WorkflowRunStatus,
        error: Option<&str>,
    ) -> Result<(), String> {
        self.inner.update_run_status(run_id, status, error)?;
        self.broadcast_run();
        Ok(())
    }

    fn add_run_usage(
        &self,
        run_id: &str,
        input_tokens: i64,
        output_tokens: i64,
        est_cost_cents: i64,
    ) -> Result<(), String> {
        self.inner
            .add_run_usage(run_id, input_tokens, output_tokens, est_cost_cents)
    }

    fn load_dedup_state(&self, namespace: &str) -> Result<(bool, BTreeSet<String>), String> {
        self.inner.load_dedup_state(namespace)
    }

    fn save_dedup_keys(
        &self,
        namespace: &str,
        keys: &[(String, TriggerCursorState)],
    ) -> Result<(), String> {
        self.inner.save_dedup_keys(namespace, keys)
    }
}

struct ServerStepRunner {
    runtime: StepRuntime,
    packs: ServerStepPackRegistry,
}

impl StepRunner for ServerStepRunner {
    fn execute(&self, ctx: StepContext) -> BoxFuture<'_, StepOutcome> {
        Box::pin(async move { self.packs.dispatch(&self.runtime, &ctx).await })
    }
}

#[cfg(test)]
mod tests {
    use crate::workflow_packs::agents::parse_local_pty_outcome;
    use crate::workflow_packs::eliv_pack::format_handoff_prompt;
    use eliv_workflow::ExitPortSpec;
    use serde_json::json;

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

        let file_json = r#"{"port":"needs_fix","payload":{"brief":"Fix CSS alignment"},"summary":"Found CSS bug"}"#;
        let (port, payload, summary) =
            parse_local_pty_outcome(Some(file_json), None, &ports).unwrap();
        assert_eq!(port, "needs_fix");
        assert_eq!(payload["brief"], "Fix CSS alignment");
        assert_eq!(summary, "Found CSS bug");

        let bad_json = r#"{"port":"needs_fix","payload":{}}"#;
        assert!(parse_local_pty_outcome(Some(bad_json), None, &ports).is_err());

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
