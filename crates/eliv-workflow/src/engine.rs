//! ComfyUI-style typed DAG checkpoint runner with:
//! - Unified port-branching for both AI Agents and deterministic nodes
//! - `Normal | Bypass | Mute` semantics on Nodes and Containers
//! - Inline `workflow.subgraph` execution
//! - Step checkpoints, unchosen-branch skipping, and Retry from failed step
//! - Safe-by-default `WaitingApproval` pause & edit-before-send resume
//! - Dry-run side-effect interception and branch/failure simulation
//! - Per-backend concurrency semaphores and configurable (`0` = unlimited) caps

use crate::catalog::{NodeRegistry, NodeRole, SideEffectLevel};
use crate::expr::{eval_bool, lookup_path, render_template, render_value_templates};
use crate::ir::{EdgeKind, GraphEdge, GraphNode, NodeGroup, NodeState, SubgraphBody, WorkflowGraph};
use crate::types::{TYPE_FLOW, TypeRegistry};
use crate::validate::{ValidationIssue, validate_graph};
use eliv_core::db::Db;
use eliv_core::workflows::{
    FinishWorkflowRunStep, NewWorkflowApproval, NewWorkflowRunStep, TriggerCursorState,
    UpsertTriggerCursor, WorkflowRunStatus, WorkflowRunStepRecord, WorkflowStepStatus,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use thiserror::Error;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("workflow graph validation failed with {0} issue(s)")]
    ValidationFailed(usize, Vec<ValidationIssue>),

    #[error("checkpoint store error: {0}")]
    Store(String),
}

/// Configurable execution caps (`0` = unlimited).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionLimits {
    /// Default per-agent turn limit (`0` = unlimited).
    pub max_turns: u32,
    /// Default per-step timeout in seconds (`0` = unlimited).
    pub step_timeout_secs: u64,
    /// Optional daily cloud spend cap in cents (`0` = unlimited).
    pub daily_spend_cap_cents: u64,
}

impl Default for ExecutionLimits {
    fn default() -> Self {
        Self {
            max_turns: 25,
            step_timeout_secs: 300,
            daily_spend_cap_cents: 0,
        }
    }
}

type BackendSemaphoreMap = BTreeMap<String, (usize, Arc<Semaphore>)>;

/// Per-backend concurrency limiter (`max_concurrent <= 0` means unlimited).
#[derive(Debug, Default, Clone)]
pub struct BackendLimiter {
    semaphores: Arc<Mutex<BackendSemaphoreMap>>,
}

impl BackendLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn acquire(
        &self,
        backend_id: &str,
        max_concurrent: i64,
    ) -> Option<OwnedSemaphorePermit> {
        if max_concurrent <= 0 {
            return None;
        }
        let limit = usize::try_from(max_concurrent).unwrap_or(1).max(1);
        let sem = {
            let mut guard = self.semaphores.lock().expect("backend limiter mutex poisoned");
            match guard.get(backend_id) {
                Some((existing_limit, sem)) if *existing_limit == limit => Arc::clone(sem),
                _ => {
                    let fresh = Arc::new(Semaphore::new(limit));
                    guard.insert(backend_id.to_string(), (limit, Arc::clone(&fresh)));
                    fresh
                }
            }
        };
        sem.acquire_owned().await.ok()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum SimulatedOutcome {
    ForcePort { port: String, output: Value },
    ForceFail { error: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResumedApproval {
    pub node_id: String,
    pub approved: bool,
    pub edited_payload: Option<Value>,
}

#[derive(Debug, Clone, Default)]
pub struct RunOptions {
    pub dry_run: bool,
    pub limits: ExecutionLimits,
    pub params: Value,
    /// Per-node `require_approval` policy overrides from `project_workflows.autonomy_json`.
    pub autonomy: BTreeMap<String, bool>,
    pub simulations: BTreeMap<String, SimulatedOutcome>,
    pub resumed_approval: Option<ResumedApproval>,
}

/// Context passed to a [`StepRunner`] when executing an external, AI, or side-effect node.
#[derive(Debug, Clone)]
pub struct StepContext {
    pub run_id: String,
    pub node_id: String,
    pub node_kind: String,
    pub label: String,
    /// Persisted `workflow_run_steps.id` row for live checkpoint updates (e.g. managed remote IDs).
    pub step_id: Option<i64>,
    /// Trace from a prior attempt or interrupted resumable step for this node.
    pub previous_trace: Option<Value>,
    /// Node config after applying wired inputs and `{{...}}` template substitution (preserving `{{secret.*}}`).
    pub inputs: Value,
    /// Capability descriptors wired into an agent's `tools` port.
    pub wired_tools: Vec<Value>,
    /// Playbook/skill descriptors wired into an agent's `skills` port.
    pub wired_skills: Vec<Value>,
    pub trigger_payload: Value,
    pub limits: ExecutionLimits,
}

#[derive(Debug, Clone)]
pub enum StepOutcome {
    Completed {
        selected_ports: Vec<String>,
        output: Value,
        trace: Option<Value>,
        turns_used: i64,
        input_tokens: i64,
        output_tokens: i64,
        est_cost_cents: i64,
        session_id: Option<String>,
    },
    WaitingApproval {
        title: String,
        action_kind: String,
        preview: Value,
    },
    Cancelled {
        reason: String,
        trace: Option<Value>,
    },
    Failed {
        error: String,
        trace: Option<Value>,
    },
}

impl StepOutcome {
    pub fn ok(selected_ports: Vec<String>, output: Value) -> Self {
        Self::Completed {
            selected_ports,
            output,
            trace: None,
            turns_used: 0,
            input_tokens: 0,
            output_tokens: 0,
            est_cost_cents: 0,
            session_id: None,
        }
    }
}

/// Runtime adapter executing non-pure step kinds (`agent`, `action.*`, `session.handoff`, `notify.eliv`).
pub trait StepRunner: Send + Sync {
    fn execute(&self, ctx: StepContext) -> BoxFuture<'_, StepOutcome>;
}

/// Persistence boundary for step checkpoints, approvals, and run status updates.
pub trait RunCheckpointStore: Send + Sync {
    fn load_steps(&self, run_id: &str) -> Result<Vec<WorkflowRunStepRecord>, String>;
    fn record_step_start(&self, step: NewWorkflowRunStep) -> Result<i64, String>;
    fn record_step_finish(&self, step_id: i64, finish: FinishWorkflowRunStep) -> Result<(), String>;
    fn record_approval(&self, approval: NewWorkflowApproval) -> Result<(), String>;
    fn update_run_status(
        &self,
        run_id: &str,
        status: WorkflowRunStatus,
        error: Option<&str>,
    ) -> Result<(), String>;
    fn add_run_usage(
        &self,
        run_id: &str,
        input_tokens: i64,
        output_tokens: i64,
        est_cost_cents: i64,
    ) -> Result<(), String>;

    /// Loads `(already_seeded, seen_keys)` for a `logic.dedup` namespace.
    fn load_dedup_state(&self, _namespace: &str) -> Result<(bool, BTreeSet<String>), String> {
        Ok((false, BTreeSet::new()))
    }

    /// Persists newly observed keys and marks the namespace baseline as seeded.
    fn save_dedup_keys(
        &self,
        _namespace: &str,
        _keys: &[(String, TriggerCursorState)],
    ) -> Result<(), String> {
        Ok(())
    }
}

/// Production SQLite-backed checkpoint store.
pub struct DbCheckpointStore<'a> {
    db: &'a Db,
    binding_id: Option<String>,
    template_id: Option<String>,
}

impl<'a> DbCheckpointStore<'a> {
    pub fn new(db: &'a Db) -> Self {
        Self {
            db,
            binding_id: None,
            template_id: None,
        }
    }

    pub fn with_scope(mut self, binding_id: Option<String>, template_id: Option<String>) -> Self {
        self.binding_id = binding_id;
        self.template_id = template_id;
        self
    }
}

impl RunCheckpointStore for DbCheckpointStore<'_> {
    fn load_steps(&self, run_id: &str) -> Result<Vec<WorkflowRunStepRecord>, String> {
        self.db
            .list_workflow_run_steps(run_id)
            .map_err(|e| e.to_string())
    }

    fn record_step_start(&self, step: NewWorkflowRunStep) -> Result<i64, String> {
        self.db
            .create_workflow_run_step(step)
            .map(|rec| rec.id)
            .map_err(|e| e.to_string())
    }

    fn record_step_finish(&self, step_id: i64, finish: FinishWorkflowRunStep) -> Result<(), String> {
        self.db
            .finish_workflow_run_step(step_id, finish)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn record_approval(&self, approval: NewWorkflowApproval) -> Result<(), String> {
        self.db
            .create_workflow_approval(approval)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn update_run_status(
        &self,
        run_id: &str,
        status: WorkflowRunStatus,
        error: Option<&str>,
    ) -> Result<(), String> {
        self.db
            .update_workflow_run_status(run_id, status, error)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn add_run_usage(
        &self,
        run_id: &str,
        input_tokens: i64,
        output_tokens: i64,
        est_cost_cents: i64,
    ) -> Result<(), String> {
        self.db
            .add_workflow_run_usage(run_id, input_tokens, output_tokens, est_cost_cents)
            .map_err(|e| e.to_string())
    }

    fn load_dedup_state(&self, namespace: &str) -> Result<(bool, BTreeSet<String>), String> {
        if let Some(ref bid) = self.binding_id {
            let prefix = format!("dedup:{namespace}:");
            let sentinel = format!("{prefix}__seeded__");
            let cursors = self
                .db
                .list_trigger_cursors(bid)
                .map_err(|e| e.to_string())?;
            let mut seeded = false;
            let mut keys = BTreeSet::new();
            for c in cursors {
                if c.dedup_key == sentinel {
                    seeded = true;
                } else if let Some(rest) = c.dedup_key.strip_prefix(&prefix) {
                    seeded = true;
                    keys.insert(rest.to_string());
                }
            }
            return Ok((seeded, keys));
        }

        let kv_key = format!(
            "wf_dedup:{}:{namespace}",
            self.template_id.as_deref().unwrap_or("adhoc")
        );
        let Some(val) = self
            .db
            .get_workflow_kv_json(&kv_key)
            .map_err(|e| e.to_string())?
        else {
            return Ok((false, BTreeSet::new()));
        };
        let seeded = val.get("seeded").and_then(Value::as_bool).unwrap_or(false);
        let keys = val
            .get("keys")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        Ok((seeded, keys))
    }

    fn save_dedup_keys(
        &self,
        namespace: &str,
        keys: &[(String, TriggerCursorState)],
    ) -> Result<(), String> {
        if let Some(ref bid) = self.binding_id {
            let prefix = format!("dedup:{namespace}:");
            self.db
                .upsert_trigger_cursor(UpsertTriggerCursor {
                    binding_id: bid.clone(),
                    dedup_key: format!("{prefix}__seeded__"),
                    state: TriggerCursorState::Ignored,
                    payload: Some(json!({ "seeded": true })),
                })
                .map_err(|e| e.to_string())?;
            for (k, state) in keys {
                self.db
                    .upsert_trigger_cursor(UpsertTriggerCursor {
                        binding_id: bid.clone(),
                        dedup_key: format!("{prefix}{k}"),
                        state: *state,
                        payload: None,
                    })
                    .map_err(|e| e.to_string())?;
            }
            return Ok(());
        }

        let kv_key = format!(
            "wf_dedup:{}:{namespace}",
            self.template_id.as_deref().unwrap_or("adhoc")
        );
        let (_, mut existing) = self.load_dedup_state(namespace)?;
        for (k, _) in keys {
            existing.insert(k.clone());
        }
        let mut list: Vec<String> = existing.into_iter().collect();
        if list.len() > 2000 {
            let drain = list.len() - 2000;
            list.drain(..drain);
        }
        self.db
            .set_workflow_kv_json(&kv_key, &json!({ "seeded": true, "keys": list }))
            .map_err(|e| e.to_string())
    }
}

/// In-memory checkpoint store for fast unit tests.
#[derive(Debug, Default)]
pub struct MemoryCheckpointStore {
    next_id: Mutex<i64>,
    pub steps: Mutex<Vec<WorkflowRunStepRecord>>,
    pub approvals: Mutex<Vec<NewWorkflowApproval>>,
    pub run_status: Mutex<BTreeMap<String, (WorkflowRunStatus, Option<String>)>>,
    pub run_usage: Mutex<BTreeMap<String, (i64, i64, i64)>>,
    pub dedup_state: Mutex<BTreeMap<String, (bool, BTreeSet<String>)>>,
}

impl RunCheckpointStore for MemoryCheckpointStore {
    fn load_steps(&self, run_id: &str) -> Result<Vec<WorkflowRunStepRecord>, String> {
        Ok(self
            .steps
            .lock()
            .expect("steps mutex")
            .iter()
            .filter(|s| s.run_id == run_id)
            .cloned()
            .collect())
    }

    fn record_step_start(&self, step: NewWorkflowRunStep) -> Result<i64, String> {
        let mut id_guard = self.next_id.lock().expect("id mutex");
        *id_guard += 1;
        let id = *id_guard;
        self.steps.lock().expect("steps mutex").push(WorkflowRunStepRecord {
            id,
            run_id: step.run_id,
            node_id: step.node_id,
            node_kind: step.node_kind,
            attempt: step.attempt,
            status: step.status,
            selected_ports: vec![],
            input: step.input,
            output: None,
            trace: None,
            session_id: step.session_id,
            turns_used: 0,
            input_tokens: 0,
            output_tokens: 0,
            est_cost_cents: 0,
            error_message: None,
            started_at: Some(1),
            finished_at: None,
        });
        Ok(id)
    }

    fn record_step_finish(&self, step_id: i64, finish: FinishWorkflowRunStep) -> Result<(), String> {
        let mut steps = self.steps.lock().expect("steps mutex");
        if let Some(step) = steps.iter_mut().find(|s| s.id == step_id) {
            step.status = finish.status.unwrap_or(WorkflowStepStatus::Succeeded);
            step.selected_ports = finish.selected_ports;
            step.output = finish.output;
            step.trace = finish.trace;
            if finish.session_id.is_some() {
                step.session_id = finish.session_id;
            }
            step.turns_used = finish.turns_used;
            step.input_tokens = finish.input_tokens;
            step.output_tokens = finish.output_tokens;
            step.est_cost_cents = finish.est_cost_cents;
            step.error_message = finish.error_message;
            step.finished_at = Some(2);
        }
        Ok(())
    }

    fn record_approval(&self, approval: NewWorkflowApproval) -> Result<(), String> {
        self.approvals.lock().expect("approvals mutex").push(approval);
        Ok(())
    }

    fn update_run_status(
        &self,
        run_id: &str,
        status: WorkflowRunStatus,
        error: Option<&str>,
    ) -> Result<(), String> {
        self.run_status
            .lock()
            .expect("status mutex")
            .insert(run_id.to_string(), (status, error.map(String::from)));
        Ok(())
    }

    fn add_run_usage(
        &self,
        run_id: &str,
        input_tokens: i64,
        output_tokens: i64,
        est_cost_cents: i64,
    ) -> Result<(), String> {
        let mut guard = self.run_usage.lock().expect("usage mutex");
        let entry = guard.entry(run_id.to_string()).or_default();
        entry.0 += input_tokens;
        entry.1 += output_tokens;
        entry.2 += est_cost_cents;
        Ok(())
    }

    fn load_dedup_state(&self, namespace: &str) -> Result<(bool, BTreeSet<String>), String> {
        let guard = self.dedup_state.lock().expect("dedup mutex");
        Ok(guard
            .get(namespace)
            .cloned()
            .unwrap_or_else(|| (false, BTreeSet::new())))
    }

    fn save_dedup_keys(
        &self,
        namespace: &str,
        keys: &[(String, TriggerCursorState)],
    ) -> Result<(), String> {
        let mut guard = self.dedup_state.lock().expect("dedup mutex");
        let entry = guard
            .entry(namespace.to_string())
            .or_insert_with(|| (false, BTreeSet::new()));
        entry.0 = true;
        for (k, _) in keys {
            entry.1.insert(k.clone());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunResult {
    pub run_id: String,
    pub status: WorkflowRunStatus,
    pub error_message: Option<String>,
    pub node_outputs: BTreeMap<String, Value>,
    pub skipped_nodes: Vec<String>,
    pub pending_approval_node: Option<String>,
}

pub struct WorkflowEngine {
    pub types: TypeRegistry,
    pub nodes: NodeRegistry,
}

impl WorkflowEngine {
    pub fn with_builtins() -> Self {
        Self {
            types: TypeRegistry::with_builtins(),
            nodes: NodeRegistry::with_builtins(),
        }
    }

    pub fn new(types: TypeRegistry, nodes: NodeRegistry) -> Self {
        Self { types, nodes }
    }

    /// Executes a workflow run from the beginning, retries from failed steps using persisted
    /// checkpoints, or resumes after a human approval decision.
    pub async fn run_or_resume(
        &self,
        run_id: &str,
        graph: &WorkflowGraph,
        trigger_payload: Value,
        options: &RunOptions,
        runner: &dyn StepRunner,
        store: &dyn RunCheckpointStore,
    ) -> Result<RunResult, EngineError> {
        let issues = validate_graph(graph, &self.types, &self.nodes);
        if !issues.is_empty() {
            return Err(EngineError::ValidationFailed(issues.len(), issues));
        }

        store
            .update_run_status(run_id, WorkflowRunStatus::Running, None)
            .map_err(EngineError::Store)?;

        let existing_steps = store.load_steps(run_id).map_err(EngineError::Store)?;
        let mut latest_by_node: BTreeMap<String, WorkflowRunStepRecord> = BTreeMap::new();
        for st in existing_steps {
            let replace = latest_by_node
                .get(&st.node_id)
                .is_none_or(|prev| st.attempt >= prev.attempt);
            if replace {
                latest_by_node.insert(st.node_id.clone(), st);
            }
        }

        let exec = self
            .execute_layer(
                run_id,
                &graph.groups,
                &graph.nodes,
                &graph.edges,
                &trigger_payload,
                None,
                options,
                runner,
                Some(store),
                &latest_by_node,
            )
            .await?;

        store
            .update_run_status(run_id, exec.status, exec.error_message.as_deref())
            .map_err(EngineError::Store)?;

        Ok(RunResult {
            run_id: run_id.to_string(),
            status: exec.status,
            error_message: exec.error_message,
            node_outputs: exec.node_outputs,
            skipped_nodes: exec.skipped_nodes,
            pending_approval_node: exec.pending_approval_node,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_layer<'a>(
        &'a self,
        run_id: &'a str,
        groups: &'a [NodeGroup],
        layer_nodes: &'a [GraphNode],
        edges: &'a [GraphEdge],
        trigger_payload: &'a Value,
        subgraph_inputs: Option<BTreeMap<String, Value>>,
        options: &'a RunOptions,
        runner: &'a dyn StepRunner,
        store: Option<&'a dyn RunCheckpointStore>,
        checkpoints: &'a BTreeMap<String, WorkflowRunStepRecord>,
    ) -> BoxFuture<'a, Result<LayerOutcome, EngineError>> {
        Box::pin(async move {
            let order = topo_sort(layer_nodes, edges);
            let node_map: BTreeMap<&str, &GraphNode> =
                layer_nodes.iter().map(|n| (n.id.as_str(), n)).collect();

            let mut active_ports: BTreeSet<(String, String)> = BTreeSet::new();
            let mut node_outputs: BTreeMap<String, Value> = BTreeMap::new();
            let mut skipped_nodes: Vec<String> = Vec::new();
            let mut subgraph_output_values: BTreeMap<String, Value> = BTreeMap::new();
            let mut subgraph_output_flow_ports: Vec<String> = Vec::new();

            for node_id in order {
                let Some(&node) = node_map.get(node_id.as_str()) else {
                    continue;
                };

                // Capability declaration nodes never execute as runtime steps; they feed wired agents.
                if self
                    .nodes
                    .get(&node.kind)
                    .is_some_and(|d| d.role == NodeRole::Tool)
                {
                    continue;
                }

                // Check incoming flow reachability: if a node has incoming flow edges, at least one
                // source flow port must have been activated.
                let incoming_flow: Vec<&GraphEdge> = edges
                    .iter()
                    .filter(|e| e.to == node.id && e.kind == EdgeKind::Flow)
                    .collect();
                if !incoming_flow.is_empty()
                    && !incoming_flow
                        .iter()
                        .any(|e| active_ports.contains(&(e.from.clone(), e.from_port.clone())))
                {
                    skipped_nodes.push(node.id.clone());
                    if let Some(st) = store
                        && !checkpoints.contains_key(&node.id)
                    {
                        let step_id = st
                            .record_step_start(NewWorkflowRunStep {
                                run_id: run_id.to_string(),
                                node_id: node.id.clone(),
                                node_kind: node.kind.clone(),
                                attempt: 1,
                                status: WorkflowStepStatus::Skipped,
                                input: None,
                                session_id: None,
                            })
                            .map_err(EngineError::Store)?;
                        st.record_step_finish(
                            step_id,
                            FinishWorkflowRunStep {
                                status: Some(WorkflowStepStatus::Skipped),
                                ..Default::default()
                            },
                        )
                        .map_err(EngineError::Store)?;
                    }
                    continue;
                }

                // Replay already-succeeded checkpoint on retry/resume (zero upstream re-execution!).
                // Exception: ephemeral `git.worktree` scratch directories cleaned up after a prior
                // failure must be re-created if their checkout path no longer exists on disk.
                if let Some(prev) = checkpoints.get(&node.id)
                    && prev.status == WorkflowStepStatus::Succeeded
                {
                    let stale_worktree = node.kind == "git.worktree"
                        && prev
                            .output
                            .as_ref()
                            .and_then(|o| o.get("path"))
                            .and_then(Value::as_str)
                            .is_some_and(|p| !std::path::Path::new(p).is_dir());
                    if !stale_worktree {
                        for port in &prev.selected_ports {
                            active_ports.insert((node.id.clone(), port.clone()));
                        }
                        if let Some(ref out) = prev.output {
                            node_outputs.insert(node.id.clone(), out.clone());
                        }
                        continue;
                    }
                }

                // Effective state (combining node state + enclosing Container states)
                let eff_state = effective_state_in_layer(groups, node);
                if eff_state == NodeState::Mute {
                    skipped_nodes.push(node.id.clone());
                    if let Some(st) = store {
                        let attempt = next_attempt(checkpoints, &node.id);
                        let step_id = st
                            .record_step_start(NewWorkflowRunStep {
                                run_id: run_id.to_string(),
                                node_id: node.id.clone(),
                                node_kind: node.kind.clone(),
                                attempt,
                                status: WorkflowStepStatus::Skipped,
                                input: None,
                                session_id: None,
                            })
                            .map_err(EngineError::Store)?;
                        st.record_step_finish(
                            step_id,
                            FinishWorkflowRunStep {
                                status: Some(WorkflowStepStatus::Skipped),
                                trace: Some(json!({ "muted": true })),
                                ..Default::default()
                            },
                        )
                        .map_err(EngineError::Store)?;
                    }
                    continue;
                }

                // Subgraph boundary nodes
                if node.kind == "subgraph.input" {
                    let mut out_obj = Map::new();
                    if let Some(ref ins) = subgraph_inputs {
                        for (k, v) in ins {
                            out_obj.insert(k.clone(), v.clone());
                            active_ports.insert((node.id.clone(), k.clone()));
                        }
                    }
                    // Activate any outgoing flow ports on subgraph.input
                    for e in edges.iter().filter(|e| e.from == node.id && e.kind == EdgeKind::Flow) {
                        active_ports.insert((node.id.clone(), e.from_port.clone()));
                    }
                    node_outputs.insert(node.id.clone(), Value::Object(out_obj));
                    continue;
                }
                if node.kind == "subgraph.output" {
                    for e in edges.iter().filter(|e| e.to == node.id) {
                        if e.kind == EdgeKind::Flow {
                            if active_ports.contains(&(e.from.clone(), e.from_port.clone())) {
                                subgraph_output_flow_ports.push(e.to_port.clone());
                            }
                        } else if let Some(val) =
                            resolve_edge_output(&node_outputs, &e.from, &e.from_port)
                        {
                            subgraph_output_values.insert(e.to_port.clone(), val);
                        }
                    }
                    continue;
                }

                // Assemble template context + resolved node inputs (wired data overrides inline widget)
                let ctx_val = build_context_value(trigger_payload, &options.params, &node_outputs);
                let resolved_inputs =
                    resolve_node_inputs(node, edges, &node_outputs, &ctx_val);

                // Bypass semantics: skip execution and pass flow/data straight through.
                if eff_state == NodeState::Bypass {
                    let pass_ports = default_bypass_flow_ports(node, &self.nodes, edges);
                    for p in &pass_ports {
                        active_ports.insert((node.id.clone(), p.clone()));
                    }
                    let pass_output = resolved_inputs.clone();
                    node_outputs.insert(node.id.clone(), pass_output.clone());
                    if let Some(st) = store {
                        let attempt = next_attempt(checkpoints, &node.id);
                        let step_id = st
                            .record_step_start(NewWorkflowRunStep {
                                run_id: run_id.to_string(),
                                node_id: node.id.clone(),
                                node_kind: node.kind.clone(),
                                attempt,
                                status: WorkflowStepStatus::Running,
                                input: Some(resolved_inputs),
                                session_id: None,
                            })
                            .map_err(EngineError::Store)?;
                        st.record_step_finish(
                            step_id,
                            FinishWorkflowRunStep {
                                status: Some(WorkflowStepStatus::Succeeded),
                                selected_ports: pass_ports,
                                output: Some(pass_output),
                                trace: Some(json!({ "bypassed": true })),
                                ..Default::default()
                            },
                        )
                        .map_err(EngineError::Store)?;
                    }
                    continue;
                }

                let existing_cp = checkpoints.get(&node.id);
                let resumable_step_id = existing_cp.and_then(|prev| {
                    let is_resumable = prev.status == WorkflowStepStatus::Running
                        && prev
                            .trace
                            .as_ref()
                            .and_then(|t| t.get("managed_resumable"))
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                    is_resumable.then_some(prev.id)
                });
                let previous_trace = existing_cp.and_then(|prev| prev.trace.clone());

                let step_id = if let Some(existing_id) = resumable_step_id {
                    Some(existing_id)
                } else if let Some(st) = store {
                    let attempt = next_attempt(checkpoints, &node.id);
                    Some(
                        st.record_step_start(NewWorkflowRunStep {
                            run_id: run_id.to_string(),
                            node_id: node.id.clone(),
                            node_kind: node.kind.clone(),
                            attempt,
                            status: WorkflowStepStatus::Running,
                            input: Some(resolved_inputs.clone()),
                            session_id: None,
                        })
                        .map_err(EngineError::Store)?,
                    )
                } else {
                    None
                };

                // Check simulation overrides first
                let outcome = if let Some(sim) = options.simulations.get(&node.id) {
                    match sim {
                        SimulatedOutcome::ForceFail { error } => StepOutcome::Failed {
                            error: error.clone(),
                            trace: Some(json!({ "simulated": true })),
                        },
                        SimulatedOutcome::ForcePort { port, output } => StepOutcome::Completed {
                            selected_ports: vec![port.clone()],
                            output: wrap_port_output(port, output.clone()),
                            trace: Some(json!({ "simulated": true, "forced_port": port })),
                            turns_used: 0,
                            input_tokens: 0,
                            output_tokens: 0,
                            est_cost_cents: 0,
                            session_id: None,
                        },
                    }
                } else {
                    self.execute_single_node(
                        run_id,
                        step_id,
                        previous_trace,
                        node,
                        edges,
                        &node_map,
                        resolved_inputs,
                        trigger_payload,
                        &ctx_val,
                        options,
                        runner,
                        store,
                    )
                    .await?
                };

                match outcome {
                    StepOutcome::Completed {
                        selected_ports,
                        output,
                        trace,
                        turns_used,
                        input_tokens,
                        output_tokens,
                        est_cost_cents,
                        session_id,
                    } => {
                        for p in &selected_ports {
                            active_ports.insert((node.id.clone(), p.clone()));
                        }
                        node_outputs.insert(node.id.clone(), output.clone());
                        if let (Some(st), Some(sid)) = (store, step_id) {
                            st.record_step_finish(
                                sid,
                                FinishWorkflowRunStep {
                                    status: Some(WorkflowStepStatus::Succeeded),
                                    selected_ports,
                                    output: Some(output),
                                    trace,
                                    session_id,
                                    turns_used,
                                    input_tokens,
                                    output_tokens,
                                    est_cost_cents,
                                    error_message: None,
                                },
                            )
                            .map_err(EngineError::Store)?;
                            if input_tokens > 0 || output_tokens > 0 || est_cost_cents > 0 {
                                st.add_run_usage(
                                    run_id,
                                    input_tokens,
                                    output_tokens,
                                    est_cost_cents,
                                )
                                .map_err(EngineError::Store)?;
                            }
                        }
                    }
                    StepOutcome::WaitingApproval {
                        title,
                        action_kind,
                        preview,
                    } => {
                        if let (Some(st), Some(sid)) = (store, step_id) {
                            st.record_step_finish(
                                sid,
                                FinishWorkflowRunStep {
                                    status: Some(WorkflowStepStatus::WaitingApproval),
                                    trace: Some(json!({ "waiting_approval": true, "preview": preview })),
                                    ..Default::default()
                                },
                            )
                            .map_err(EngineError::Store)?;
                            st.record_approval(NewWorkflowApproval {
                                id: ulid::Ulid::new().to_string(),
                                run_id: run_id.to_string(),
                                step_id: sid,
                                node_id: node.id.clone(),
                                title,
                                action_kind,
                                preview,
                            })
                            .map_err(EngineError::Store)?;
                        }
                        return Ok(LayerOutcome {
                            status: WorkflowRunStatus::WaitingApproval,
                            error_message: None,
                            node_outputs,
                            skipped_nodes,
                            pending_approval_node: Some(node.id.clone()),
                            subgraph_output_values,
                            subgraph_output_flow_ports,
                        });
                    }
                    StepOutcome::Cancelled { reason, trace } => {
                        if let (Some(st), Some(sid)) = (store, step_id) {
                            st.record_step_finish(
                                sid,
                                FinishWorkflowRunStep {
                                    status: Some(WorkflowStepStatus::Cancelled),
                                    trace,
                                    error_message: Some(reason.clone()),
                                    ..Default::default()
                                },
                            )
                            .map_err(EngineError::Store)?;
                        }
                        return Ok(LayerOutcome {
                            status: WorkflowRunStatus::Cancelled,
                            error_message: Some(reason),
                            node_outputs,
                            skipped_nodes,
                            pending_approval_node: None,
                            subgraph_output_values,
                            subgraph_output_flow_ports,
                        });
                    }
                    StepOutcome::Failed { error, trace } => {
                        if let (Some(st), Some(sid)) = (store, step_id) {
                            st.record_step_finish(
                                sid,
                                FinishWorkflowRunStep {
                                    status: Some(WorkflowStepStatus::Failed),
                                    trace,
                                    error_message: Some(error.clone()),
                                    ..Default::default()
                                },
                            )
                            .map_err(EngineError::Store)?;
                        }
                        return Ok(LayerOutcome {
                            status: WorkflowRunStatus::Failed,
                            error_message: Some(error),
                            node_outputs,
                            skipped_nodes,
                            pending_approval_node: None,
                            subgraph_output_values,
                            subgraph_output_flow_ports,
                        });
                    }
                }
            }

            Ok(LayerOutcome {
                status: WorkflowRunStatus::Succeeded,
                error_message: None,
                node_outputs,
                skipped_nodes,
                pending_approval_node: None,
                subgraph_output_values,
                subgraph_output_flow_ports,
            })
        })
    }

    #[allow(clippy::too_many_arguments)]
    async fn execute_single_node(
        &self,
        run_id: &str,
        step_id: Option<i64>,
        previous_trace: Option<Value>,
        node: &GraphNode,
        edges: &[GraphEdge],
        node_map: &BTreeMap<&str, &GraphNode>,
        mut resolved_inputs: Value,
        trigger_payload: &Value,
        ctx_val: &Value,
        options: &RunOptions,
        runner: &dyn StepRunner,
        store: Option<&dyn RunCheckpointStore>,
    ) -> Result<StepOutcome, EngineError> {
        match node.kind.as_str() {
            k if is_trigger_kind(k) => {
                let mut out = match trigger_payload.clone() {
                    Value::Object(map) => map,
                    other => {
                        let mut m = Map::new();
                        m.insert("value".to_string(), other);
                        m
                    }
                };
                out.insert("payload".to_string(), trigger_payload.clone());
                Ok(StepOutcome::ok(vec!["out".to_string()], Value::Object(out)))
            }
            k if k.starts_with("primitive.") => {
                let val = resolved_inputs.get("value").cloned().unwrap_or(Value::Null);
                Ok(StepOutcome::ok(vec![], json!({ "value": val })))
            }
            "logic.router" => {
                let mut eval_ctx = ctx_val.clone();
                if let Some(obj) = eval_ctx.as_object_mut()
                    && let Some(data) = resolved_inputs.get("data")
                {
                    obj.insert("input".to_string(), data.clone());
                }
                let mut chosen: Option<String> = None;
                if let Some(branches) = resolved_inputs.get("branches").and_then(Value::as_array) {
                    for br in branches {
                        let port = br.get("port").and_then(Value::as_str).unwrap_or("");
                        let expr = br.get("expr").and_then(Value::as_str).unwrap_or("false");
                        match eval_bool(expr, &eval_ctx) {
                            Ok(true) => {
                                chosen = Some(port.to_string());
                                break;
                            }
                            Ok(false) => {}
                            Err(err) => {
                                return Ok(StepOutcome::Failed {
                                    error: format!("Router branch '{port}' expression failed: {err}"),
                                    trace: None,
                                });
                            }
                        }
                    }
                }
                let matched = chosen.unwrap_or_else(|| {
                    resolved_inputs
                        .get("default_port")
                        .and_then(Value::as_str)
                        .unwrap_or("default")
                        .to_string()
                });
                Ok(StepOutcome::ok(
                    vec![matched.clone()],
                    json!({ "matched_port": matched }),
                ))
            }
            "logic.if_bool" => {
                let cond = resolved_inputs
                    .get("cond")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let port = if cond { "true" } else { "false" };
                Ok(StepOutcome::ok(vec![port.to_string()], json!({ "cond": cond })))
            }
            "logic.transform" => {
                let mut eval_ctx = ctx_val.clone();
                if let Some(obj) = eval_ctx.as_object_mut()
                    && let Some(data) = resolved_inputs.get("data")
                {
                    obj.insert("input".to_string(), data.clone());
                }
                let tpl = resolved_inputs
                    .get("template")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let rendered_text = render_template(tpl, &eval_ctx);
                let rendered_json = resolved_inputs
                    .get("json_template")
                    .filter(|v| !v.is_null())
                    .map(|v| render_value_templates(v, &eval_ctx))
                    .unwrap_or_else(|| json!({ "text": rendered_text }));
                Ok(StepOutcome::ok(
                    vec!["out".to_string()],
                    json!({ "text": rendered_text, "json": rendered_json }),
                ))
            }
            "logic.dedup" => {
                let items = resolved_inputs
                    .get("items")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if items.is_empty() {
                    return Ok(StepOutcome::ok(
                        vec!["empty".to_string()],
                        json!({ "items": [], "count": 0, "seeded": false, "skipped_burst": 0 }),
                    ));
                }
                let key_path = resolved_inputs
                    .get("key_path")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("dedup_key");
                let namespace = resolved_inputs
                    .get("namespace")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&node.id);
                let seed_first_run = node
                    .config
                    .get("seed_first_run")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let max_per_run = node
                    .config
                    .get("max_per_run")
                    .and_then(Value::as_u64)
                    .unwrap_or(5) as usize;

                let (already_seeded, mut seen) = if let Some(st) = store {
                    st.load_dedup_state(namespace).map_err(EngineError::Store)?
                } else {
                    (false, BTreeSet::new())
                };

                let keyed: Vec<(String, Value)> = items
                    .into_iter()
                    .map(|item| (extract_dedup_key(&item, key_path), item))
                    .collect();

                if seed_first_run && !already_seeded {
                    let seed_records: Vec<(String, TriggerCursorState)> = keyed
                        .iter()
                        .map(|(k, _)| (k.clone(), TriggerCursorState::Ignored))
                        .collect();
                    if !options.dry_run
                        && let Some(st) = store
                    {
                        st.save_dedup_keys(namespace, &seed_records)
                            .map_err(EngineError::Store)?;
                    }
                    return Ok(StepOutcome::ok(
                        vec!["empty".to_string()],
                        json!({
                            "items": [],
                            "count": 0,
                            "seeded": true,
                            "seeded_count": seed_records.len(),
                            "skipped_burst": 0,
                        }),
                    ));
                }

                let mut emit = Vec::new();
                let mut skipped_burst = 0usize;
                let mut to_save = Vec::new();
                for (k, item) in keyed {
                    if !seen.insert(k.clone()) {
                        continue;
                    }
                    if max_per_run == 0 || emit.len() < max_per_run {
                        emit.push(item);
                        to_save.push((k, TriggerCursorState::Fired));
                    } else {
                        skipped_burst += 1;
                        to_save.push((k, TriggerCursorState::SkippedBurst));
                    }
                }
                if !options.dry_run
                    && let Some(st) = store
                {
                    st.save_dedup_keys(namespace, &to_save)
                        .map_err(EngineError::Store)?;
                }
                let port = if emit.is_empty() { "empty" } else { "new_items" };
                let count = emit.len();
                Ok(StepOutcome::ok(
                    vec![port.to_string()],
                    json!({
                        "items": emit,
                        "count": count,
                        "seeded": false,
                        "skipped_burst": skipped_burst,
                    }),
                ))
            }
            "logic.for_each" => {
                let items = resolved_inputs
                    .get("items")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if items.is_empty() {
                    return Ok(StepOutcome::ok(
                        vec!["empty".to_string()],
                        json!({ "results": [], "count": 0, "failed_count": 0 }),
                    ));
                }
                let max_items = node
                    .config
                    .get("max_items")
                    .and_then(Value::as_u64)
                    .unwrap_or(10) as usize;
                let continue_on_error = resolved_inputs
                    .get("continue_on_error")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let capped: Vec<Value> = if max_items > 0 {
                    items.into_iter().take(max_items).collect()
                } else {
                    items
                };

                let Some(body) = node.subgraph.as_deref() else {
                    let count = capped.len();
                    let first = capped.first().cloned().unwrap_or(Value::Null);
                    return Ok(StepOutcome::ok(
                        vec!["done".to_string()],
                        json!({
                            "results": capped,
                            "items": capped,
                            "first": first,
                            "count": count,
                            "failed_count": 0,
                        }),
                    ));
                };

                let mut results = Vec::with_capacity(capped.len());
                let mut failed_count = 0usize;
                for (idx, item) in capped.into_iter().enumerate() {
                    let mut sub_inputs = BTreeMap::new();
                    sub_inputs.insert("item".to_string(), item.clone());
                    sub_inputs.insert("index".to_string(), json!(idx));
                    if let Some(obj) = item.as_object() {
                        for p in &body.inputs {
                            if let Some(v) = obj.get(&p.id) {
                                sub_inputs.insert(p.id.clone(), v.clone());
                            }
                        }
                    }
                    let mut iter_trigger = match trigger_payload.clone() {
                        Value::Object(m) => m,
                        _ => Map::new(),
                    };
                    if let Some(obj) = item.as_object() {
                        for (k, v) in obj {
                            iter_trigger.insert(k.clone(), v.clone());
                        }
                    }
                    iter_trigger.insert("item".to_string(), item.clone());
                    iter_trigger.insert("index".to_string(), json!(idx));
                    let iter_trigger_val = Value::Object(iter_trigger);

                    let empty_cp = BTreeMap::new();
                    let inner = self
                        .execute_layer(
                            run_id,
                            &body.groups,
                            &body.nodes,
                            &body.edges,
                            &iter_trigger_val,
                            Some(sub_inputs),
                            options,
                            runner,
                            None,
                            &empty_cp,
                        )
                        .await?;
                    match inner.status {
                        WorkflowRunStatus::Succeeded => {
                            let mut out_obj = Map::new();
                            for (k, v) in inner.subgraph_output_values {
                                out_obj.insert(k, v);
                            }
                            results.push(json!({
                                "index": idx,
                                "ok": true,
                                "output": Value::Object(out_obj),
                            }));
                        }
                        WorkflowRunStatus::WaitingApproval => {
                            return Ok(StepOutcome::WaitingApproval {
                                title: format!("{} (item #{})", node.label, idx + 1),
                                action_kind: "for_each_gate".to_string(),
                                preview: json!({
                                    "index": idx,
                                    "item": item,
                                    "pending_node": inner.pending_approval_node,
                                }),
                            });
                        }
                        WorkflowRunStatus::Cancelled => {
                            return Ok(StepOutcome::Cancelled {
                                reason: inner
                                    .error_message
                                    .unwrap_or_else(|| "Workflow run cancelled".to_string()),
                                trace: Some(json!({ "results": results })),
                            });
                        }
                        _ => {
                            failed_count += 1;
                            let err = inner
                                .error_message
                                .unwrap_or_else(|| "For Each item failed".to_string());
                            results.push(json!({
                                "index": idx,
                                "ok": false,
                                "error": err,
                            }));
                            if !continue_on_error {
                                return Ok(StepOutcome::Failed {
                                    error: format!("For Each failed on item #{}: {err}", idx + 1),
                                    trace: Some(json!({ "results": results })),
                                });
                            }
                        }
                    }
                }
                let count = results.len();
                Ok(StepOutcome::ok(
                    vec!["done".to_string()],
                    json!({
                        "results": results,
                        "count": count,
                        "failed_count": failed_count,
                    }),
                ))
            }
            "gate.approval" => {
                if let Some(ref resumed) = options.resumed_approval
                    && resumed.node_id == node.id
                {
                    let final_payload = resumed
                        .edited_payload
                        .clone()
                        .or_else(|| resolved_inputs.get("payload").cloned())
                        .unwrap_or_else(|| json!({}));
                    let port = if resumed.approved { "approved" } else { "rejected" };
                    return Ok(StepOutcome::ok(
                        vec![port.to_string()],
                        json!({ "ok": resumed.approved, "payload": final_payload }),
                    ));
                }
                if options.dry_run {
                    let payload = resolved_inputs
                        .get("payload")
                        .cloned()
                        .unwrap_or_else(|| json!({}));
                    return Ok(StepOutcome::Completed {
                        selected_ports: vec!["approved".to_string()],
                        output: json!({ "ok": true, "payload": payload, "dry_run": true }),
                        trace: Some(json!({ "dry_run": true, "auto_approved": true })),
                        turns_used: 0,
                        input_tokens: 0,
                        output_tokens: 0,
                        est_cost_cents: 0,
                        session_id: None,
                    });
                }
                let title = resolved_inputs
                    .get("title")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(&node.label)
                    .to_string();
                Ok(StepOutcome::WaitingApproval {
                    title,
                    action_kind: "gate".to_string(),
                    preview: resolved_inputs,
                })
            }
            "workflow.subgraph" => {
                let Some(body) = node.subgraph.as_deref() else {
                    return Ok(StepOutcome::Failed {
                        error: format!("Subgraph node '{}' has no body", node.id),
                        trace: None,
                    });
                };
                self.execute_subgraph(run_id, body, resolved_inputs, trigger_payload, options, runner)
                    .await
            }
            _ => {
                // Check mutating side-effect policy (dry-run interception & safe-by-default approval gate).
                let is_mutating = is_node_mutating(node, &self.nodes, &resolved_inputs);
                if is_mutating && options.dry_run {
                    let ports = default_success_flow_ports(node, &self.nodes);
                    return Ok(StepOutcome::Completed {
                        selected_ports: ports,
                        output: json!({
                            "dry_run": true,
                            "ok": true,
                            "would_execute": resolved_inputs
                        }),
                        trace: Some(json!({
                            "dry_run": true,
                            "intercepted_side_effect": node.kind,
                            "would_execute": resolved_inputs
                        })),
                        turns_used: 0,
                        input_tokens: 0,
                        output_tokens: 0,
                        est_cost_cents: 0,
                        session_id: None,
                    });
                }

                let requires_approval = effective_require_approval(node, is_mutating, options);
                if requires_approval {
                    match &options.resumed_approval {
                        Some(resumed) if resumed.node_id == node.id => {
                            if !resumed.approved {
                                return Ok(StepOutcome::Failed {
                                    error: format!("Approval rejected for node '{}'", node.id),
                                    trace: Some(json!({ "approval_rejected": true })),
                                });
                            }
                            if let Some(ref edited) = resumed.edited_payload {
                                merge_edited_payload(&mut resolved_inputs, edited);
                            }
                        }
                        _ => {
                            return Ok(StepOutcome::WaitingApproval {
                                title: node.label.clone(),
                                action_kind: approval_action_kind(node, &resolved_inputs),
                                preview: resolved_inputs,
                            });
                        }
                    }
                }

                // Collect wired tools & skills for agent nodes
                let mut wired_tools = Vec::new();
                let mut wired_skills = Vec::new();
                for e in edges.iter().filter(|e| e.to == node.id) {
                    if let Some(&src) = node_map.get(e.from.as_str()) {
                        match e.kind {
                            EdgeKind::Tool => wired_tools.push(json!({
                                "id": src.id,
                                "kind": src.kind,
                                "label": src.label,
                                "config": src.config,
                            })),
                            EdgeKind::Skill => wired_skills.push(json!({
                                "id": src.id,
                                "kind": src.kind,
                                "label": src.label,
                                "config": src.config,
                            })),
                            _ => {}
                        }
                    }
                }

                let ctx = StepContext {
                    run_id: run_id.to_string(),
                    node_id: node.id.clone(),
                    node_kind: node.kind.clone(),
                    label: node.label.clone(),
                    step_id,
                    previous_trace,
                    inputs: resolved_inputs,
                    wired_tools,
                    wired_skills,
                    trigger_payload: trigger_payload.clone(),
                    limits: options.limits.clone(),
                };
                Ok(runner.execute(ctx).await)
            }
        }
    }

    async fn execute_subgraph(
        &self,
        run_id: &str,
        body: &SubgraphBody,
        resolved_inputs: Value,
        trigger_payload: &Value,
        options: &RunOptions,
        runner: &dyn StepRunner,
    ) -> Result<StepOutcome, EngineError> {
        let mut sub_inputs = BTreeMap::new();
        if let Some(obj) = resolved_inputs.as_object() {
            for (k, v) in obj {
                sub_inputs.insert(k.clone(), v.clone());
            }
        }
        let empty_cp = BTreeMap::new();
        let inner = self
            .execute_layer(
                run_id,
                &body.groups,
                &body.nodes,
                &body.edges,
                trigger_payload,
                Some(sub_inputs),
                options,
                runner,
                None,
                &empty_cp,
            )
            .await?;
        match inner.status {
            WorkflowRunStatus::Succeeded => {
                let mut out_obj = Map::new();
                for (k, v) in inner.subgraph_output_values {
                    out_obj.insert(k, v);
                }
                let ports = if inner.subgraph_output_flow_ports.is_empty() {
                    body.outputs
                        .iter()
                        .filter(|p| p.type_id == TYPE_FLOW)
                        .map(|p| p.id.clone())
                        .collect()
                } else {
                    inner.subgraph_output_flow_ports
                };
                Ok(StepOutcome::ok(ports, Value::Object(out_obj)))
            }
            WorkflowRunStatus::WaitingApproval => Ok(StepOutcome::WaitingApproval {
                title: "Subgraph approval required".to_string(),
                action_kind: "gate".to_string(),
                preview: json!({ "pending_node": inner.pending_approval_node }),
            }),
            WorkflowRunStatus::Cancelled => Ok(StepOutcome::Cancelled {
                reason: inner
                    .error_message
                    .unwrap_or_else(|| "Subgraph execution cancelled".to_string()),
                trace: None,
            }),
            _ => Ok(StepOutcome::Failed {
                error: inner
                    .error_message
                    .unwrap_or_else(|| "Subgraph execution failed".to_string()),
                trace: None,
            }),
        }
    }
}

struct LayerOutcome {
    status: WorkflowRunStatus,
    error_message: Option<String>,
    node_outputs: BTreeMap<String, Value>,
    skipped_nodes: Vec<String>,
    pending_approval_node: Option<String>,
    subgraph_output_values: BTreeMap<String, Value>,
    subgraph_output_flow_ports: Vec<String>,
}

fn next_attempt(checkpoints: &BTreeMap<String, WorkflowRunStepRecord>, node_id: &str) -> i64 {
    checkpoints.get(node_id).map_or(1, |prev| prev.attempt + 1)
}

fn effective_state_in_layer(groups: &[NodeGroup], node: &GraphNode) -> NodeState {
    let mut state = node.state;
    for group in groups {
        if group.contains_node(node) {
            match (state, group.effective_state()) {
                (_, NodeState::Mute) => state = NodeState::Mute,
                (NodeState::Normal, NodeState::Bypass) => state = NodeState::Bypass,
                _ => {}
            }
        }
    }
    state
}

fn topo_sort(nodes: &[GraphNode], edges: &[GraphEdge]) -> Vec<String> {
    let mut in_deg: BTreeMap<&str, usize> = nodes.iter().map(|n| (n.id.as_str(), 0usize)).collect();
    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for e in edges {
        if in_deg.contains_key(e.from.as_str()) && in_deg.contains_key(e.to.as_str()) {
            adj.entry(e.from.as_str()).or_default().push(e.to.as_str());
            if let Some(d) = in_deg.get_mut(e.to.as_str()) {
                *d += 1;
            }
        }
    }
    let mut queue: VecDeque<&str> = nodes
        .iter()
        .filter(|n| in_deg.get(n.id.as_str()).copied().unwrap_or(0) == 0)
        .map(|n| n.id.as_str())
        .collect();
    let mut order = Vec::with_capacity(nodes.len());
    while let Some(curr) = queue.pop_front() {
        order.push(curr.to_string());
        if let Some(nexts) = adj.get(curr) {
            for &nxt in nexts {
                if let Some(d) = in_deg.get_mut(nxt) {
                    *d -= 1;
                    if *d == 0 {
                        queue.push_back(nxt);
                    }
                }
            }
        }
    }
    order
}

fn build_context_value(
    trigger_payload: &Value,
    params: &Value,
    node_outputs: &BTreeMap<String, Value>,
) -> Value {
    let mut root = Map::new();
    root.insert("trigger".to_string(), trigger_payload.clone());
    root.insert("params".to_string(), params.clone());
    for (node_id, out) in node_outputs {
        root.insert(node_id.clone(), out.clone());
    }
    Value::Object(root)
}

fn resolve_edge_output(
    node_outputs: &BTreeMap<String, Value>,
    from_node: &str,
    from_port: &str,
) -> Option<Value> {
    let out = node_outputs.get(from_node)?;
    if let Some(field) = out.get(from_port) {
        return Some(field.clone());
    }
    Some(out.clone())
}

fn resolve_node_inputs(
    node: &GraphNode,
    edges: &[GraphEdge],
    node_outputs: &BTreeMap<String, Value>,
    ctx_val: &Value,
) -> Value {
    let mut rendered = render_value_templates(&node.config, ctx_val);
    let Some(obj) = rendered.as_object_mut() else {
        return rendered;
    };
    for e in edges.iter().filter(|e| e.to == node.id && e.kind == EdgeKind::Data) {
        if let Some(val) = resolve_edge_output(node_outputs, &e.from, &e.from_port) {
            obj.insert(e.to_port.clone(), val);
        }
    }
    rendered
}

fn is_node_mutating(node: &GraphNode, registry: &NodeRegistry, inputs: &Value) -> bool {
    match node.kind.as_str() {
        "action.http" => !inputs
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("GET")
            .eq_ignore_ascii_case("GET"),
        "action.command" => !inputs
            .get("read_only")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        _ => registry
            .get(&node.kind)
            .is_some_and(|d| d.side_effect_level == SideEffectLevel::Mutating),
    }
}

fn effective_require_approval(node: &GraphNode, is_mutating: bool, options: &RunOptions) -> bool {
    if !is_mutating {
        return false;
    }
    // `session.handoff` spawns an interactive terminal for the user; it is not an external write gate.
    if node.kind == "session.handoff" {
        return false;
    }
    if let Some(&override_val) = options.autonomy.get(&node.id) {
        return override_val;
    }
    node.config
        .get("require_approval")
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

fn approval_action_kind(node: &GraphNode, inputs: &Value) -> String {
    match node.kind.as_str() {
        "github.pr.review" => {
            let verdict = inputs
                .get("verdict")
                .and_then(Value::as_str)
                .unwrap_or("comment");
            format!("github_pr_review_{verdict}")
        }
        "github.pr.comment" => "github_pr_comment".to_string(),
        "github.pr.label" => "github_pr_label".to_string(),
        "action.github_pr" => {
            let op = inputs
                .get("operation")
                .and_then(Value::as_str)
                .unwrap_or("comment");
            format!("github_pr_{op}")
        }
        "action.http" => "http".to_string(),
        "action.command" => "command".to_string(),
        other => other.to_string(),
    }
}

fn is_trigger_kind(kind: &str) -> bool {
    kind.starts_with("trigger.") || kind.contains(".trigger.")
}

fn extract_dedup_key(item: &Value, key_path: &str) -> String {
    let parts: Vec<String> = key_path
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .filter_map(|p| {
            let v = lookup_path(item, p)?;
            match v {
                Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
                Value::Number(n) => Some(n.to_string()),
                Value::Bool(b) => Some(b.to_string()),
                _ => None,
            }
        })
        .collect();
    if parts.is_empty() {
        item.to_string()
    } else {
        parts.join(":")
    }
}

fn merge_edited_payload(target: &mut Value, edited: &Value) {
    match (target.as_object_mut(), edited.as_object()) {
        (Some(dst), Some(src)) => {
            for (k, v) in src {
                // Policy controls can never be modified via edited payload.
                if matches!(k.as_str(), "require_approval" | "agent_callable" | "read_only") {
                    continue;
                }
                dst.insert(k.clone(), v.clone());
            }
        }
        _ => *target = edited.clone(),
    }
}

fn default_success_flow_ports(node: &GraphNode, registry: &NodeRegistry) -> Vec<String> {
    match node.kind.as_str() {
        "action.http" => vec!["ok_flow".to_string()],
        "action.command" => vec!["pass".to_string()],
        _ => registry
            .get(&node.kind)
            .and_then(|d| {
                d.outputs
                    .iter()
                    .find(|o| o.type_id == TYPE_FLOW)
                    .map(|o| vec![o.id.clone()])
            })
            .unwrap_or_else(|| vec!["out".to_string()]),
    }
}

fn default_bypass_flow_ports(
    node: &GraphNode,
    registry: &NodeRegistry,
    edges: &[GraphEdge],
) -> Vec<String> {
    let outgoing: Vec<String> = edges
        .iter()
        .filter(|e| e.from == node.id && e.kind == EdgeKind::Flow)
        .map(|e| e.from_port.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if !outgoing.is_empty() {
        return vec![outgoing[0].clone()];
    }
    default_success_flow_ports(node, registry)
}

fn wrap_port_output(port: &str, output: Value) -> Value {
    let mut map = Map::new();
    map.insert(port.to_string(), output.clone());
    map.insert("result".to_string(), output);
    Value::Object(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{NodeUi, SubgraphPort};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct MockRunner {
        calls: Mutex<Vec<String>>,
        fail_node: Option<String>,
        fail_remaining: AtomicUsize,
    }

    impl MockRunner {
        fn new() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                fail_node: None,
                fail_remaining: AtomicUsize::new(0),
            }
        }

        fn failing_once(node_id: &str) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                fail_node: Some(node_id.to_string()),
                fail_remaining: AtomicUsize::new(1),
            }
        }

        fn recorded_calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl StepRunner for MockRunner {
        fn execute(&self, ctx: StepContext) -> BoxFuture<'_, StepOutcome> {
            Box::pin(async move {
                self.calls.lock().unwrap().push(ctx.node_id.clone());
                if self.fail_node.as_deref() == Some(ctx.node_id.as_str())
                    && self.fail_remaining.fetch_sub(1, Ordering::SeqCst) > 0
                {
                    return StepOutcome::Failed {
                        error: "transient failure".to_string(),
                        trace: None,
                    };
                }
                match ctx.node_kind.as_str() {
                    "agent" => StepOutcome::Completed {
                        selected_ports: vec!["lgtm".to_string()],
                        output: json!({
                            "lgtm": { "summary": "Looks great!" },
                            "result": { "summary": "Looks great!" },
                            "text": "Looks great!"
                        }),
                        trace: Some(json!({ "tools_count": ctx.wired_tools.len() })),
                        turns_used: 3,
                        input_tokens: 1200,
                        output_tokens: 300,
                        est_cost_cents: 2,
                        session_id: None,
                    },
                    "action.github_pr" => StepOutcome::ok(
                        vec!["out".to_string()],
                        json!({ "ok": true, "body_sent": ctx.inputs.get("body").cloned().unwrap_or(Value::Null) }),
                    ),
                    _ => StepOutcome::ok(vec!["out".to_string()], json!({ "ok": true })),
                }
            })
        }
    }

    fn node(id: &str, kind: &str, config: Value) -> GraphNode {
        GraphNode {
            id: id.to_string(),
            kind: kind.to_string(),
            label: id.to_string(),
            config,
            state: NodeState::Normal,
            pinned: false,
            collapsed: false,
            color: None,
            subgraph: None,
            ui: NodeUi::default(),
        }
    }

    fn pr_review_graph() -> WorkflowGraph {
        WorkflowGraph {
            schema_version: 1,
            id: "pr-review-gate".into(),
            name: "PR Review Gate".into(),
            description: String::new(),
            groups: vec![],
            nodes: vec![
                node("trig_pr", "trigger.github_pr", json!({})),
                node(
                    "router",
                    "logic.router",
                    json!({
                        "branches": [
                            { "port": "code", "expr": "trigger.files.any(p => glob(p, 'crates/**'))" }
                        ],
                        "default_port": "ignored"
                    }),
                ),
                node("tool_ws", "tool.builtin", json!({ "tool": "fs.workspace" })),
                node(
                    "agent_review",
                    "agent",
                    json!({
                        "outputs": [{ "port": "lgtm" }, { "port": "needs_changes" }]
                    }),
                ),
                node(
                    "act_lgtm",
                    "action.github_pr",
                    json!({
                        "operation": "approve",
                        "body": "{{agent_review.lgtm.summary}}",
                        "require_approval": true
                    }),
                ),
                node(
                    "act_comment",
                    "action.github_pr",
                    json!({
                        "operation": "comment",
                        "body": "{{agent_review.needs_changes.summary}}",
                        "require_approval": true
                    }),
                ),
            ],
            edges: vec![
                GraphEdge { id: "e1".into(), kind: EdgeKind::Flow, from: "trig_pr".into(), from_port: "out".into(), to: "router".into(), to_port: "in".into() },
                GraphEdge { id: "e2".into(), kind: EdgeKind::Flow, from: "router".into(), from_port: "code".into(), to: "agent_review".into(), to_port: "entry".into() },
                GraphEdge { id: "e3".into(), kind: EdgeKind::Tool, from: "tool_ws".into(), from_port: "tool".into(), to: "agent_review".into(), to_port: "tools".into() },
                GraphEdge { id: "e4".into(), kind: EdgeKind::Flow, from: "agent_review".into(), from_port: "lgtm".into(), to: "act_lgtm".into(), to_port: "in".into() },
                GraphEdge { id: "e5".into(), kind: EdgeKind::Flow, from: "agent_review".into(), from_port: "needs_changes".into(), to: "act_comment".into(), to_port: "in".into() },
            ],
        }
    }

    #[tokio::test]
    async fn dry_run_intercepts_mutating_actions_and_skips_unchosen_branch() {
        let engine = WorkflowEngine::with_builtins();
        let graph = pr_review_graph();
        let runner = MockRunner::new();
        let store = MemoryCheckpointStore::default();
        let opts = RunOptions { dry_run: true, ..Default::default() };

        let res = engine
            .run_or_resume(
                "run-dry",
                &graph,
                json!({ "number": 42, "files": ["crates/eliv-core/src/lib.rs"] }),
                &opts,
                &runner,
                &store,
            )
            .await
            .unwrap();

        assert_eq!(res.status, WorkflowRunStatus::Succeeded);
        // Agent ran, mutating PR action was intercepted by dry-run (never reached MockRunner),
        // and unchosen `act_comment` was skipped!
        assert_eq!(runner.recorded_calls(), vec!["agent_review"]);
        assert!(res.skipped_nodes.contains(&"act_comment".to_string()));
        assert_eq!(res.node_outputs["act_lgtm"]["dry_run"], json!(true));
        assert_eq!(
            res.node_outputs["act_lgtm"]["would_execute"]["body"],
            json!("Looks great!")
        );
    }

    #[tokio::test]
    async fn approval_gate_pauses_and_resumes_with_edited_payload_without_rerunning_agent() {
        let engine = WorkflowEngine::with_builtins();
        let graph = pr_review_graph();
        let runner = MockRunner::new();
        let store = MemoryCheckpointStore::default();
        let payload = json!({ "number": 99, "files": ["crates/eliv-server/src/lib.rs"] });

        // Pass 1: runs agent, then pauses at `act_lgtm` waiting for approval
        let paused = engine
            .run_or_resume("run-appr", &graph, payload.clone(), &RunOptions::default(), &runner, &store)
            .await
            .unwrap();
        assert_eq!(paused.status, WorkflowRunStatus::WaitingApproval);
        assert_eq!(paused.pending_approval_node.as_deref(), Some("act_lgtm"));
        assert_eq!(runner.recorded_calls(), vec!["agent_review"]);
        assert_eq!(store.approvals.lock().unwrap().len(), 1);

        // Pass 2: user approves with an edited body -> agent is NOT re-run (checkpointed!), action executes with edited body!
        let resume_opts = RunOptions {
            resumed_approval: Some(ResumedApproval {
                node_id: "act_lgtm".to_string(),
                approved: true,
                edited_payload: Some(json!({ "body": "LGTM — edited by human" })),
            }),
            ..Default::default()
        };
        let done = engine
            .run_or_resume("run-appr", &graph, payload, &resume_opts, &runner, &store)
            .await
            .unwrap();
        assert_eq!(done.status, WorkflowRunStatus::Succeeded);
        assert_eq!(runner.recorded_calls(), vec!["agent_review", "act_lgtm"]);
        assert_eq!(
            done.node_outputs["act_lgtm"]["body_sent"],
            json!("LGTM — edited by human")
        );
    }

    #[tokio::test]
    async fn retry_from_failed_step_skips_succeeded_upstream_checkpoints() {
        let engine = WorkflowEngine::with_builtins();
        let graph = pr_review_graph();
        let runner = MockRunner::failing_once("act_lgtm");
        let store = MemoryCheckpointStore::default();
        let payload = json!({ "number": 100, "files": ["crates/a.rs"] });
        let mut opts = RunOptions::default();
        opts.autonomy.insert("act_lgtm".to_string(), false); // autonomous opt-in

        // Attempt 1: agent succeeds, act_lgtm fails
        let failed = engine
            .run_or_resume("run-retry", &graph, payload.clone(), &opts, &runner, &store)
            .await
            .unwrap();
        assert_eq!(failed.status, WorkflowRunStatus::Failed);
        assert_eq!(runner.recorded_calls(), vec!["agent_review", "act_lgtm"]);

        // Attempt 2: agent is replayed from checkpoint; ONLY act_lgtm retries and succeeds!
        let retried = engine
            .run_or_resume("run-retry", &graph, payload, &opts, &runner, &store)
            .await
            .unwrap();
        assert_eq!(retried.status, WorkflowRunStatus::Succeeded);
        assert_eq!(runner.recorded_calls(), vec!["agent_review", "act_lgtm", "act_lgtm"]);
    }

    #[tokio::test]
    async fn mute_halts_branch_bypass_forwards_and_subgraphs_execute_inline() {
        let engine = WorkflowEngine::with_builtins();
        let runner = MockRunner::new();
        let store = MemoryCheckpointStore::default();

        // Subgraph containing a transform node
        let sub = SubgraphBody {
            inputs: vec![
                SubgraphPort { id: "in".into(), label: "In".into(), type_id: "flow".into() },
                SubgraphPort { id: "msg".into(), label: "Msg".into(), type_id: "text".into() },
            ],
            outputs: vec![
                SubgraphPort { id: "out".into(), label: "Out".into(), type_id: "flow".into() },
                SubgraphPort { id: "formatted".into(), label: "Formatted".into(), type_id: "text".into() },
            ],
            groups: vec![],
            nodes: vec![
                node("si", "subgraph.input", json!({})),
                node("tx", "logic.transform", json!({ "template": "Hi {{si.msg}}!" })),
                node("so", "subgraph.output", json!({})),
            ],
            edges: vec![
                GraphEdge { id: "se1".into(), kind: EdgeKind::Flow, from: "si".into(), from_port: "in".into(), to: "tx".into(), to_port: "in".into() },
                GraphEdge { id: "se2".into(), kind: EdgeKind::Flow, from: "tx".into(), from_port: "out".into(), to: "so".into(), to_port: "out".into() },
                GraphEdge { id: "se3".into(), kind: EdgeKind::Data, from: "tx".into(), from_port: "text".into(), to: "so".into(), to_port: "formatted".into() },
            ],
        };
        let mut sg_node = node("sg1", "workflow.subgraph", json!({}));
        sg_node.subgraph = Some(Box::new(sub));

        let mut bypassed = node("n_bypass", "notify.eliv", json!({ "message": "skip me" }));
        bypassed.state = NodeState::Bypass;
        let mut muted = node("n_mute", "notify.eliv", json!({ "message": "halt" }));
        muted.state = NodeState::Mute;

        let graph = WorkflowGraph {
            schema_version: 1,
            id: "sub-and-states".into(),
            name: "Subgraph & States".into(),
            description: String::new(),
            groups: vec![],
            nodes: vec![
                node("t", "trigger.action", json!({})),
                sg_node,
                bypassed,
                muted,
                node("after_mute", "notify.eliv", json!({ "message": "never" })),
            ],
            edges: vec![
                GraphEdge { id: "e1".into(), kind: EdgeKind::Flow, from: "t".into(), from_port: "out".into(), to: "sg1".into(), to_port: "in".into() },
                GraphEdge { id: "e2".into(), kind: EdgeKind::Data, from: "t".into(), from_port: "notes".into(), to: "sg1".into(), to_port: "msg".into() },
                GraphEdge { id: "e3".into(), kind: EdgeKind::Flow, from: "sg1".into(), from_port: "out".into(), to: "n_bypass".into(), to_port: "in".into() },
                GraphEdge { id: "e4".into(), kind: EdgeKind::Flow, from: "n_bypass".into(), from_port: "out".into(), to: "n_mute".into(), to_port: "in".into() },
                GraphEdge { id: "e5".into(), kind: EdgeKind::Flow, from: "n_mute".into(), from_port: "out".into(), to: "after_mute".into(), to_port: "in".into() },
            ],
        };

        let res = engine
            .run_or_resume(
                "run-sub",
                &graph,
                json!({ "notes": "World" }),
                &RunOptions::default(),
                &runner,
                &store,
            )
            .await
            .unwrap();

        assert_eq!(res.status, WorkflowRunStatus::Succeeded);
        assert_eq!(res.node_outputs["sg1"]["formatted"], json!("Hi World!"));
        // Neither bypassed, muted, nor downstream of muted invoked the runner!
        assert!(runner.recorded_calls().is_empty());
        assert!(res.skipped_nodes.contains(&"n_mute".to_string()));
        assert!(res.skipped_nodes.contains(&"after_mute".to_string()));
    }

    #[tokio::test]
    async fn backend_limiter_treats_zero_as_unlimited_and_caps_positive_concurrency() {
        let limiter = BackendLimiter::new();
        assert!(limiter.acquire("local-llm", 0).await.is_none());
        let p1 = limiter.acquire("local-llm", 1).await;
        assert!(p1.is_some());
        drop(p1);
        let p2 = limiter.acquire("local-llm", 1).await;
        assert!(p2.is_some());
    }

    #[tokio::test]
    async fn logic_dedup_baseline_seeds_first_run_and_emits_only_unseen_next_run() {
        let engine = WorkflowEngine::with_builtins();
        let store = MemoryCheckpointStore::default();
        let runner = MockRunner::new();

        let graph = WorkflowGraph {
            schema_version: 1,
            id: "dedup-test".into(),
            name: "Dedup Test".into(),
            description: String::new(),
            groups: vec![],
            nodes: vec![
                node("trig", "trigger.schedule", json!({})),
                node(
                    "dedup",
                    "logic.dedup",
                    json!({
                        "key_path": "number,head_sha",
                        "seed_first_run": true,
                        "max_per_run": 2
                    }),
                ),
                node("notify", "notify.eliv", json!({ "title": "New PRs" })),
            ],
            edges: vec![
                GraphEdge { id: "e1".into(), kind: EdgeKind::Flow, from: "trig".into(), from_port: "out".into(), to: "dedup".into(), to_port: "in".into() },
                GraphEdge { id: "e2".into(), kind: EdgeKind::Data, from: "trig".into(), from_port: "payload".into(), to: "dedup".into(), to_port: "items".into() },
                GraphEdge { id: "e3".into(), kind: EdgeKind::Flow, from: "dedup".into(), from_port: "new_items".into(), to: "notify".into(), to_port: "in".into() },
            ],
        };

        // Run 1: existing PRs #1 and #2 are baseline-seeded; downstream notify is skipped!
        let r1 = engine
            .run_or_resume(
                "run-d1",
                &graph,
                json!([
                    { "number": 1, "head_sha": "aaa" },
                    { "number": 2, "head_sha": "bbb" }
                ]),
                &RunOptions::default(),
                &runner,
                &store,
            )
            .await
            .unwrap();
        assert_eq!(r1.status, WorkflowRunStatus::Succeeded);
        assert_eq!(r1.node_outputs["dedup"]["seeded"], json!(true));
        assert_eq!(r1.node_outputs["dedup"]["count"], json!(0));
        assert!(runner.recorded_calls().is_empty());

        // Run 2: PR #1 unchanged, PR #2 updated SHA, PR #3 new -> emits [#2, #3], calls notify!
        let r2 = engine
            .run_or_resume(
                "run-d2",
                &graph,
                json!([
                    { "number": 1, "head_sha": "aaa" },
                    { "number": 2, "head_sha": "bbb2" },
                    { "number": 3, "head_sha": "ccc" }
                ]),
                &RunOptions::default(),
                &runner,
                &store,
            )
            .await
            .unwrap();
        assert_eq!(r2.status, WorkflowRunStatus::Succeeded);
        assert_eq!(r2.node_outputs["dedup"]["seeded"], json!(false));
        assert_eq!(r2.node_outputs["dedup"]["count"], json!(2));
        assert_eq!(runner.recorded_calls(), vec!["notify"]);
    }

    #[tokio::test]
    async fn logic_for_each_iterates_embedded_subgraph_per_item() {
        let engine = WorkflowEngine::with_builtins();
        let store = MemoryCheckpointStore::default();
        let runner = MockRunner::new();

        let sub = SubgraphBody {
            inputs: vec![
                SubgraphPort { id: "in".into(), label: "In".into(), type_id: "flow".into() },
                SubgraphPort { id: "item".into(), label: "Item".into(), type_id: "json".into() },
            ],
            outputs: vec![
                SubgraphPort { id: "out".into(), label: "Out".into(), type_id: "flow".into() },
                SubgraphPort { id: "summary".into(), label: "Summary".into(), type_id: "text".into() },
            ],
            groups: vec![],
            nodes: vec![
                node("si", "subgraph.input", json!({})),
                node("tx", "logic.transform", json!({ "template": "PR #{{trigger.number}}" })),
                node("so", "subgraph.output", json!({})),
            ],
            edges: vec![
                GraphEdge { id: "s1".into(), kind: EdgeKind::Flow, from: "si".into(), from_port: "in".into(), to: "tx".into(), to_port: "in".into() },
                GraphEdge { id: "s2".into(), kind: EdgeKind::Flow, from: "tx".into(), from_port: "out".into(), to: "so".into(), to_port: "out".into() },
                GraphEdge { id: "s3".into(), kind: EdgeKind::Data, from: "tx".into(), from_port: "text".into(), to: "so".into(), to_port: "summary".into() },
            ],
        };
        let mut fe = node("loop_prs", "logic.for_each", json!({ "max_items": 5 }));
        fe.subgraph = Some(Box::new(sub));

        let graph = WorkflowGraph {
            schema_version: 1,
            id: "foreach-test".into(),
            name: "ForEach Test".into(),
            description: String::new(),
            groups: vec![],
            nodes: vec![
                node("trig", "trigger.action", json!({})),
                fe,
            ],
            edges: vec![
                GraphEdge { id: "e1".into(), kind: EdgeKind::Flow, from: "trig".into(), from_port: "out".into(), to: "loop_prs".into(), to_port: "in".into() },
                GraphEdge { id: "e2".into(), kind: EdgeKind::Data, from: "trig".into(), from_port: "payload".into(), to: "loop_prs".into(), to_port: "items".into() },
            ],
        };

        let res = engine
            .run_or_resume(
                "run-fe1",
                &graph,
                json!([{ "number": 10 }, { "number": 11 }]),
                &RunOptions::default(),
                &runner,
                &store,
            )
            .await
            .unwrap();
        assert_eq!(res.status, WorkflowRunStatus::Succeeded);
        assert_eq!(res.node_outputs["loop_prs"]["count"], json!(2));
        assert_eq!(res.node_outputs["loop_prs"]["results"][0]["output"]["summary"], json!("PR #10"));
        assert_eq!(res.node_outputs["loop_prs"]["results"][1]["output"]["summary"], json!("PR #11"));
    }
}
