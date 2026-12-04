//! Daemon-side workflow execution coordinator (`WorkflowCoordinator`) bridging `eliv-workflow`
//! to SQLite checkpoints, OS keyring secret resolution, per-backend concurrency semaphores,
//! live WebSocket `workflow.*` events, retry-from-failed-step, and approval-gate resumption.

use crate::routes::ApiError;
use crate::state::AppState;
use crate::workflows::build_live_type_registry;
use eliv_core::types::{ServerEvent, now_ms};
use eliv_core::workflows::{
    ApiBackendRecord, DecideWorkflowApproval, NewWorkflowRun, ProjectWorkflowRecord,
    SecretScrubber, WorkflowApprovalRecord, WorkflowApprovalStatus, WorkflowRunRecord,
    WorkflowRunStatus, WorkflowTriggerKind,
};
use eliv_workflow::{
    BackendLimiter, BoxFuture, DbCheckpointStore, DirectApiAgentEnv, DirectApiClient,
    ExecutionLimits, NodeRegistry, ResumedApproval, RunOptions, SecretRenderer, SimulatedOutcome,
    StepContext, StepOutcome, StepRunner, WorkflowEngine, WorkflowGraph, build_http_client,
    run_direct_api_agent, validate_graph,
};
use eliv_workflow::tools::WorkspaceToolScope;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use tracing::warn;

const MS_PER_DAY: i64 = 86_400_000;
const HTTP_ACTION_MAX_BODY_BYTES: usize = 64 * 1024;

#[derive(Clone)]
pub struct WorkflowCoordinator {
    limiter: BackendLimiter,
    http: Option<reqwest::Client>,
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
            #[cfg(test)]
            api_transport_override: None,
        }
    }

    #[cfg(test)]
    pub fn with_api_transport(mut self, transport: Arc<dyn eliv_workflow::ApiHttpTransport>) -> Self {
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

        let options = build_run_options(
            req.dry_run,
            binding.as_ref(),
            req.simulations,
            None,
        );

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
        let options = build_run_options(run.dry_run, binding.as_ref(), BTreeMap::new(), Some(resumed));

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
        let store = DbCheckpointStore::new(&state.db);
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
// ServerStepRunner (bridges WorkflowEngine -> Direct API, HTTP, Notifications)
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
                "action.http" => self.run_http_action(&ctx).await,
                "notify.eliv" => self.run_notify_action(&ctx),
                other => StepOutcome::Failed {
                    error: format!("Step runner for node kind '{other}' is not yet implemented"),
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
        if runner_kind != "direct_api" {
            return StepOutcome::Failed {
                error: format!(
                    "Agent runner '{runner_kind}' is not yet wired (only 'direct_api' is active)"
                ),
                trace: None,
            };
        }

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

fn start_of_utc_day_ms() -> i64 {
    let now = now_ms();
    now - now.rem_euclid(MS_PER_DAY)
}
