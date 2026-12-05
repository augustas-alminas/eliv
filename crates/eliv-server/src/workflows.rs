//! Workflow catalog (`GET /api/workflows/catalog`), API backend CRUD (`/api/api-backends/*`),
//! template/tool/binding CRUD, read-only run inspection, and UI-token-gated approval decisions.

use crate::routes::ApiError;
use crate::state::AppState;
use crate::workflow_runner::StartRunRequest;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use eliv_core::config::slugify_id;
use eliv_core::types::HarnessKind;
use eliv_core::workflows::{
    ApiBackendKind, ApiBackendPatch, ApiBackendRecord, ModelPricing, NewApiBackend,
    NewProjectWorkflow, NewWorkflowPreset, NewWorkflowTemplate, NewWorkflowTool,
    ProjectWorkflowPatch, ProjectWorkflowRecord, SecretScrubber, TriggerCursorState,
    UpsertTriggerCursor, WorkflowApprovalRecord, WorkflowApprovalStatus, WorkflowPresetRecord,
    WorkflowRunListQuery, WorkflowRunRecord, WorkflowRunStatus, WorkflowRunStepRecord,
    WorkflowTemplatePatch, WorkflowTemplateRecord, WorkflowToolKind, WorkflowToolPatch,
    WorkflowToolRecord, WorkflowTriggerKind,
};
use eliv_workflow::{
    ApiProviderDescriptor, ApiProviderRegistry, EnumOption, NodeRegistry, ParsedGithubPrEvent,
    TYPE_ELIV_HARNESS, TYPE_ELIV_MODEL, TYPE_ELIV_PROFILE, TYPE_ELIV_PROJECT, TypeRegistry,
    ValidationIssue, WorkflowCatalogSnapshot, WorkflowGraph, validate_graph,
    verify_hmac_sha256_header,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

fn map_core_err(err: eliv_core::CoreError) -> ApiError {
    match err {
        eliv_core::CoreError::InvalidInput(msg) | eliv_core::CoreError::Config(msg) => {
            ApiError::bad_request(msg)
        }
        eliv_core::CoreError::NotFound(msg) => ApiError::not_found(msg),
        eliv_core::CoreError::Json(err) => ApiError::bad_request(err.to_string()),
        eliv_core::CoreError::Database(err) => {
            let text = err.to_string();
            if text.contains("UNIQUE constraint failed") {
                ApiError::conflict(text)
            } else if text.contains("FOREIGN KEY constraint failed") {
                ApiError::bad_request(text)
            } else {
                ApiError::internal(text)
            }
        }
        other => ApiError::internal(other.to_string()),
    }
}

/// Builds a live [`TypeRegistry`] hydrated with currently registered providers, API backends,
/// profiles, and projects so dynamic enum types (`eliv.harness`, `eliv.model`, `eliv.profile`,
/// `eliv.project`) always reflect the live daemon state.
pub(crate) fn build_live_type_registry(state: &AppState) -> TypeRegistry {
    let mut types = TypeRegistry::with_builtins();

    let harnesses: Vec<EnumOption> = eliv_providers::all_providers()
        .into_iter()
        .filter(|p| p.kind() != HarnessKind::Shell)
        .map(|p| {
            let id = p.kind().as_str();
            let label = match p.kind() {
                HarnessKind::Claude => "Claude Code",
                HarnessKind::Agy => "Antigravity",
                HarnessKind::Pi => "Pi",
                HarnessKind::Shell => "Shell",
            };
            EnumOption::simple(id, label)
        })
        .collect();
    types.set_dynamic_options(TYPE_ELIV_HARNESS, harnesses);

    let profiles = state.db.list_profiles().unwrap_or_default();
    let profile_opts: Vec<EnumOption> = profiles
        .iter()
        .filter(|p| p.config.harness != HarnessKind::Shell)
        .map(|p| {
            let label = p.config.label.as_deref().unwrap_or(&p.name);
            EnumOption::simple(p.name.clone(), label.to_string())
        })
        .collect();
    types.set_dynamic_options(TYPE_ELIV_PROFILE, profile_opts);

    let projects = state.db.list_projects(false).unwrap_or_default();
    let project_opts: Vec<EnumOption> = projects
        .iter()
        .map(|p| EnumOption::simple(p.id.clone(), p.name.clone()))
        .collect();
    types.set_dynamic_options(TYPE_ELIV_PROJECT, project_opts);

    let mut seen_models = BTreeSet::new();
    let mut model_opts = Vec::new();
    for backend in state.db.list_api_backends().unwrap_or_default() {
        for m in backend.default_model.iter().chain(backend.models.iter()) {
            let clean = m.trim();
            if !clean.is_empty() && seen_models.insert(clean.to_string()) {
                model_opts.push(EnumOption {
                    value: clean.to_string(),
                    label: clean.to_string(),
                    description: Some(format!("Backend: {}", backend.name)),
                });
            }
        }
    }
    for prof in &profiles {
        for m in prof.config.model.iter().chain(prof.config.models.iter()) {
            let clean = m.trim();
            if !clean.is_empty() && seen_models.insert(clean.to_string()) {
                model_opts.push(EnumOption {
                    value: clean.to_string(),
                    label: clean.to_string(),
                    description: Some(format!("Profile: {}", prof.name)),
                });
            }
        }
    }
    types.set_dynamic_options(TYPE_ELIV_MODEL, model_opts);

    types
}

// ---------------------------------------------------------------------------
// Catalog & Graph validation
// ---------------------------------------------------------------------------

pub(crate) async fn get_workflow_catalog(
    State(state): State<Arc<AppState>>,
) -> Json<WorkflowCatalogSnapshot> {
    let types = build_live_type_registry(&state);
    let nodes = NodeRegistry::with_builtins();
    Json(nodes.snapshot(&types))
}

#[derive(Debug, Deserialize)]
pub(crate) struct ValidateGraphReq {
    pub graph: Value,
}

#[derive(Debug, Serialize)]
pub(crate) struct ValidateGraphResp {
    pub valid: bool,
    pub issues: Vec<ValidationIssue>,
}

pub(crate) async fn validate_workflow_graph(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ValidateGraphReq>,
) -> Result<Json<ValidateGraphResp>, ApiError> {
    let raw = serde_json::to_string(&req.graph).map_err(|e| ApiError::bad_request(e.to_string()))?;
    let graph = WorkflowGraph::from_json_str(&raw).map_err(|e| ApiError::bad_request(e.to_string()))?;
    let types = build_live_type_registry(&state);
    let nodes = NodeRegistry::with_builtins();
    let issues = validate_graph(&graph, &types, &nodes);
    Ok(Json(ValidateGraphResp {
        valid: issues.is_empty(),
        issues,
    }))
}

// ---------------------------------------------------------------------------
// API backends CRUD
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub(crate) struct CreateApiBackendReq {
    pub id: Option<String>,
    pub name: String,
    pub kind: ApiBackendKind,
    pub base_url: Option<String>,
    pub secret_ref: Option<String>,
    pub default_model: Option<String>,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent: i64,
    pub daily_spend_cap_cents: Option<i64>,
    #[serde(default)]
    pub pricing: BTreeMap<String, ModelPricing>,
    #[serde(default)]
    pub provider_config: BTreeMap<String, Value>,
}

fn default_max_concurrent() -> i64 {
    2
}

pub(crate) async fn list_api_backend_providers() -> Json<Vec<ApiProviderDescriptor>> {
    Json(ApiProviderRegistry::with_builtins().descriptors())
}

pub(crate) async fn list_api_backends(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<ApiBackendRecord>>, ApiError> {
    state
        .db
        .list_api_backends()
        .map(Json)
        .map_err(map_core_err)
}

pub(crate) async fn get_api_backend(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<ApiBackendRecord>, ApiError> {
    state
        .db
        .get_api_backend(&id)
        .map_err(map_core_err)?
        .map(Json)
        .ok_or_else(|| ApiError::not_found(format!("API backend '{id}' not found")))
}

pub(crate) async fn create_api_backend(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateApiBackendReq>,
) -> Result<(StatusCode, Json<ApiBackendRecord>), ApiError> {
    let id = req
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| ulid::Ulid::new().to_string());
    let rec = state
        .db
        .create_api_backend(NewApiBackend {
            id,
            name: req.name,
            kind: req.kind,
            base_url: req.base_url,
            secret_ref: req.secret_ref,
            default_model: req.default_model,
            models: req.models,
            max_concurrent: req.max_concurrent,
            daily_spend_cap_cents: req.daily_spend_cap_cents,
            pricing: req.pricing,
            provider_config: req.provider_config,
        })
        .map_err(map_core_err)?;
    Ok((StatusCode::CREATED, Json(rec)))
}

pub(crate) async fn update_api_backend(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(patch): Json<ApiBackendPatch>,
) -> Result<Json<ApiBackendRecord>, ApiError> {
    state
        .db
        .update_api_backend(&id, patch)
        .map_err(map_core_err)?
        .map(Json)
        .ok_or_else(|| ApiError::not_found(format!("API backend '{id}' not found")))
}

pub(crate) async fn delete_api_backend(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    if state.db.delete_api_backend(&id).map_err(map_core_err)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found(format!("API backend '{id}' not found")))
    }
}

// ---------------------------------------------------------------------------
// Workflow templates CRUD
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub(crate) struct CreateTemplateReq {
    pub id: Option<String>,
    pub slug: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub graph: Value,
    #[serde(default)]
    pub builtin: bool,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct UpdateTemplateReq {
    pub slug: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub graph: Option<Value>,
}

fn validate_and_encode_graph(state: &AppState, value: &Value) -> Result<(String, i64), ApiError> {
    let raw = serde_json::to_string(value).map_err(|e| ApiError::bad_request(e.to_string()))?;
    let graph = WorkflowGraph::from_json_str(&raw).map_err(|e| ApiError::bad_request(e.to_string()))?;
    let types = build_live_type_registry(state);
    let nodes = NodeRegistry::with_builtins();
    let issues = validate_graph(&graph, &types, &nodes);
    if !issues.is_empty() {
        let first = &issues[0];
        return Err(ApiError::bad_request(format!(
            "Invalid workflow graph ({}): {}",
            first.code, first.message
        )));
    }
    Ok((raw, i64::from(graph.schema_version)))
}

pub(crate) async fn list_workflow_templates(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<WorkflowTemplateRecord>>, ApiError> {
    state
        .db
        .list_workflow_templates()
        .map(Json)
        .map_err(map_core_err)
}

pub(crate) async fn get_workflow_template(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<WorkflowTemplateRecord>, ApiError> {
    state
        .db
        .get_workflow_template(&id)
        .map_err(map_core_err)?
        .map(Json)
        .ok_or_else(|| ApiError::not_found(format!("Workflow template '{id}' not found")))
}

pub(crate) async fn create_workflow_template(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateTemplateReq>,
) -> Result<(StatusCode, Json<WorkflowTemplateRecord>), ApiError> {
    let (graph_json, schema_version) = validate_and_encode_graph(&state, &req.graph)?;
    let id = req
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| ulid::Ulid::new().to_string());
    let slug = req
        .slug
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| slugify_id(&req.name));
    let rec = state
        .db
        .create_workflow_template(NewWorkflowTemplate {
            id,
            slug,
            name: req.name,
            description: req.description,
            graph_json,
            schema_version,
            builtin: req.builtin,
        })
        .map_err(map_core_err)?;
    Ok((StatusCode::CREATED, Json(rec)))
}

pub(crate) async fn update_workflow_template(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<UpdateTemplateReq>,
) -> Result<Json<WorkflowTemplateRecord>, ApiError> {
    let (graph_json, schema_version) = match req.graph {
        Some(ref g) => {
            let (raw, ver) = validate_and_encode_graph(&state, g)?;
            (Some(raw), Some(ver))
        }
        None => (None, None),
    };
    state
        .db
        .update_workflow_template(
            &id,
            WorkflowTemplatePatch {
                slug: req.slug,
                name: req.name,
                description: req.description,
                graph_json,
                schema_version,
            },
        )
        .map_err(map_core_err)?
        .map(Json)
        .ok_or_else(|| ApiError::not_found(format!("Workflow template '{id}' not found")))
}

pub(crate) async fn delete_workflow_template(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    if state
        .db
        .delete_workflow_template(&id)
        .map_err(map_core_err)?
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found(format!(
            "Workflow template '{id}' not found"
        )))
    }
}

// ---------------------------------------------------------------------------
// Custom workflow tools CRUD
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub(crate) struct CreateToolReq {
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub kind: WorkflowToolKind,
    #[serde(default = "default_true")]
    pub read_only: bool,
    #[serde(default)]
    pub config: Value,
}

fn default_true() -> bool {
    true
}

pub(crate) async fn list_workflow_tools(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<WorkflowToolRecord>>, ApiError> {
    state
        .db
        .list_workflow_tools()
        .map(Json)
        .map_err(map_core_err)
}

pub(crate) async fn create_workflow_tool(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateToolReq>,
) -> Result<(StatusCode, Json<WorkflowToolRecord>), ApiError> {
    let id = req
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| ulid::Ulid::new().to_string());
    let rec = state
        .db
        .create_workflow_tool(NewWorkflowTool {
            id,
            name: req.name,
            description: req.description,
            kind: req.kind,
            read_only: req.read_only,
            config: req.config,
        })
        .map_err(map_core_err)?;
    Ok((StatusCode::CREATED, Json(rec)))
}

pub(crate) async fn update_workflow_tool(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(patch): Json<WorkflowToolPatch>,
) -> Result<Json<WorkflowToolRecord>, ApiError> {
    state
        .db
        .update_workflow_tool(&id, patch)
        .map_err(map_core_err)?
        .map(Json)
        .ok_or_else(|| ApiError::not_found(format!("Workflow tool '{id}' not found")))
}

pub(crate) async fn delete_workflow_tool(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    if state.db.delete_workflow_tool(&id).map_err(map_core_err)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found(format!("Workflow tool '{id}' not found")))
    }
}

// ---------------------------------------------------------------------------
// Project workflow bindings CRUD
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub(crate) struct ListBindingsQuery {
    pub project_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreateBindingReq {
    pub id: Option<String>,
    pub project_id: Option<String>,
    pub template_id: String,
    pub name: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub pinned_action: bool,
    #[serde(default)]
    pub agent_callable: bool,
    #[serde(default = "default_empty_obj")]
    pub params: Value,
    #[serde(default = "default_empty_obj")]
    pub autonomy: Value,
}

fn default_empty_obj() -> Value {
    Value::Object(serde_json::Map::new())
}

pub(crate) async fn list_project_workflows(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ListBindingsQuery>,
) -> Result<Json<Vec<ProjectWorkflowRecord>>, ApiError> {
    state
        .db
        .list_project_workflows(query.project_id.as_deref())
        .map(Json)
        .map_err(map_core_err)
}

pub(crate) async fn create_project_workflow(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateBindingReq>,
) -> Result<(StatusCode, Json<ProjectWorkflowRecord>), ApiError> {
    let id = req
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| ulid::Ulid::new().to_string());
    let rec = state
        .db
        .create_project_workflow(NewProjectWorkflow {
            id,
            project_id: req.project_id,
            template_id: req.template_id,
            name: req.name,
            enabled: req.enabled,
            pinned_action: req.pinned_action,
            agent_callable: req.agent_callable,
            params: req.params,
            autonomy: req.autonomy,
        })
        .map_err(map_core_err)?;
    Ok((StatusCode::CREATED, Json(rec)))
}

pub(crate) async fn update_project_workflow(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(patch): Json<ProjectWorkflowPatch>,
) -> Result<Json<ProjectWorkflowRecord>, ApiError> {
    state
        .db
        .update_project_workflow(&id, patch)
        .map_err(map_core_err)?
        .map(Json)
        .ok_or_else(|| ApiError::not_found(format!("Workflow binding '{id}' not found")))
}

pub(crate) async fn delete_project_workflow(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    if state
        .db
        .delete_project_workflow(&id)
        .map_err(map_core_err)?
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found(format!(
            "Workflow binding '{id}' not found"
        )))
    }
}

// ---------------------------------------------------------------------------
// Studio Node Presets / Snippets
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub(crate) struct CreatePresetReq {
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub nodes: Vec<Value>,
    #[serde(default)]
    pub edges: Vec<Value>,
}

pub(crate) async fn list_workflow_presets(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<WorkflowPresetRecord>>, ApiError> {
    state
        .db
        .list_workflow_presets()
        .map(Json)
        .map_err(map_core_err)
}

pub(crate) async fn create_workflow_preset(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreatePresetReq>,
) -> Result<(StatusCode, Json<WorkflowPresetRecord>), ApiError> {
    let id = req
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| ulid::Ulid::new().to_string());
    let rec = state
        .db
        .create_workflow_preset(NewWorkflowPreset {
            id,
            name: req.name,
            description: req.description,
            nodes: req.nodes,
            edges: req.edges,
        })
        .map_err(map_core_err)?;
    Ok((StatusCode::CREATED, Json(rec)))
}

pub(crate) async fn delete_workflow_preset(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    if state
        .db
        .delete_workflow_preset(&id)
        .map_err(map_core_err)?
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found(format!(
            "Workflow preset '{id}' not found"
        )))
    }
}

// ---------------------------------------------------------------------------
// Runs & approvals
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub(crate) struct ListRunsQuery {
    pub project_id: Option<String>,
    pub binding_id: Option<String>,
    pub status: Option<WorkflowRunStatus>,
    pub limit: Option<usize>,
}

#[derive(Debug, Serialize)]
pub(crate) struct WorkflowRunDetailResp {
    pub run: WorkflowRunRecord,
    pub steps: Vec<WorkflowRunStepRecord>,
    pub approvals: Vec<WorkflowApprovalRecord>,
}

pub(crate) async fn list_workflow_runs(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ListRunsQuery>,
) -> Result<Json<Vec<WorkflowRunRecord>>, ApiError> {
    state
        .db
        .list_workflow_runs(&WorkflowRunListQuery {
            project_id: query.project_id,
            binding_id: query.binding_id,
            status: query.status,
            limit: query.limit,
        })
        .map(Json)
        .map_err(map_core_err)
}

pub(crate) async fn get_workflow_run_detail(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<WorkflowRunDetailResp>, ApiError> {
    let Some(run) = state.db.get_workflow_run(&id).map_err(map_core_err)? else {
        return Err(ApiError::not_found(format!("Workflow run '{id}' not found")));
    };
    let steps = state
        .db
        .list_workflow_run_steps(&id)
        .map_err(map_core_err)?;
    let approvals: Vec<WorkflowApprovalRecord> = state
        .db
        .list_workflow_approvals(None)
        .map_err(map_core_err)?
        .into_iter()
        .filter(|a| a.run_id == id)
        .collect();
    Ok(Json(WorkflowRunDetailResp {
        run,
        steps,
        approvals,
    }))
}

#[derive(Debug, Deserialize)]
pub(crate) struct ListApprovalsQuery {
    pub status: Option<WorkflowApprovalStatus>,
}

pub(crate) async fn list_workflow_approvals(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ListApprovalsQuery>,
) -> Result<Json<Vec<WorkflowApprovalRecord>>, ApiError> {
    state
        .db
        .list_workflow_approvals(query.status)
        .map(Json)
        .map_err(map_core_err)
}

#[derive(Debug, Deserialize)]
pub(crate) struct DecideApprovalReq {
    pub status: WorkflowApprovalStatus,
    pub edited_payload: Option<Value>,
    #[serde(default)]
    pub wait: bool,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct RetryRunReq {
    #[serde(default)]
    pub wait: bool,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct InvokeBindingReq {
    #[serde(default = "default_empty_obj")]
    pub input: Value,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub wait: bool,
}

pub(crate) async fn start_workflow_run(
    State(state): State<Arc<AppState>>,
    Json(req): Json<StartRunRequest>,
) -> Result<(StatusCode, Json<WorkflowRunRecord>), ApiError> {
    let run = state.workflows.start_run(Arc::clone(&state), req).await?;
    Ok((StatusCode::CREATED, Json(run)))
}

pub(crate) async fn retry_workflow_run(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    body: Option<Json<RetryRunReq>>,
) -> Result<Json<WorkflowRunRecord>, ApiError> {
    let wait = body.is_some_and(|Json(r)| r.wait);
    let run = state.workflows.retry_run(Arc::clone(&state), &id, wait).await?;
    Ok(Json(run))
}

pub(crate) async fn cancel_workflow_run(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<WorkflowRunRecord>, ApiError> {
    let run = state.workflows.cancel_run(Arc::clone(&state), &id).await?;
    Ok(Json(run))
}

/// Agent-safe manual invocation endpoint (`eliv workflow run`). Only permits invoking bindings
/// explicitly opted in via `agent_callable = true`; never permits editing policies or self-approving.
pub(crate) async fn invoke_agent_callable_binding(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    body: Option<Json<InvokeBindingReq>>,
) -> Result<(StatusCode, Json<WorkflowRunRecord>), ApiError> {
    let binding = state
        .db
        .get_project_workflow(&id)
        .map_err(map_core_err)?
        .ok_or_else(|| ApiError::not_found(format!("Workflow binding '{id}' not found")))?;
    if !binding.agent_callable {
        return Err(ApiError::forbidden(format!(
            "Workflow binding '{}' is not marked agent_callable",
            binding.name
        )));
    }
    let req = body.map(|Json(v)| v).unwrap_or_default();
    let run = state
        .workflows
        .start_run(
            Arc::clone(&state),
            StartRunRequest {
                template_id: None,
                binding_id: Some(binding.id),
                project_id: binding.project_id,
                trigger_kind: Some(WorkflowTriggerKind::Action),
                trigger_summary: Some(format!("Agent invocation: {}", binding.name)),
                trigger_payload: req.input,
                attachments: vec![],
                dry_run: req.dry_run,
                simulations: BTreeMap::new(),
                wait: req.wait,
            },
        )
        .await?;
    Ok((StatusCode::CREATED, Json(run)))
}

pub(crate) async fn decide_workflow_approval(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<DecideApprovalReq>,
) -> Result<Json<WorkflowApprovalRecord>, ApiError> {
    let decided = state
        .workflows
        .decide_and_resume_approval(
            Arc::clone(&state),
            &id,
            req.status,
            req.edited_payload,
            req.wait,
        )
        .await?;
    Ok(Json(decided))
}

// ---------------------------------------------------------------------------
// Attachments upload & lightweight status summary
// ---------------------------------------------------------------------------

const MAX_ATTACHMENT_BYTES: usize = 16 * 1024 * 1024;
const MS_PER_DAY_STATUS: i64 = 86_400_000;

#[derive(Debug, Deserialize)]
pub(crate) struct UploadAttachmentReq {
    pub filename: String,
    pub content_base64: String,
    #[serde(default)]
    pub mime_type: Option<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct UploadedAttachmentResp {
    pub path: String,
    pub filename: String,
    pub size_bytes: usize,
    pub mime_type: Option<String>,
}

pub(crate) async fn upload_workflow_attachment(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UploadAttachmentReq>,
) -> Result<(StatusCode, Json<UploadedAttachmentResp>), ApiError> {
    use base64::Engine as _;

    let raw_b64 = req
        .content_base64
        .trim()
        .split_once(";base64,")
        .map(|(_, data)| data)
        .unwrap_or_else(|| req.content_base64.trim());

    let bytes = base64::engine::general_purpose::STANDARD
        .decode(raw_b64)
        .map_err(|e| ApiError::bad_request(format!("Invalid base64 attachment data: {e}")))?;
    if bytes.is_empty() {
        return Err(ApiError::bad_request("Attachment cannot be empty"));
    }
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err(ApiError::bad_request(format!(
            "Attachment exceeds {} MiB limit",
            MAX_ATTACHMENT_BYTES / (1024 * 1024)
        )));
    }

    let safe_name = sanitize_attachment_filename(&req.filename);
    let mime_type = req.mime_type.or_else(|| {
        mime_guess::from_path(&safe_name)
            .first()
            .map(|m| m.to_string())
    });
    let size_bytes = bytes.len();
    let dir = state
        .data_dir
        .join("workflow-attachments")
        .join(ulid::Ulid::new().to_string());
    let dest = dir.join(&safe_name);
    let dest_for_io = dest.clone();

    tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(&dest_for_io, &bytes)
    })
    .await
    .map_err(|e| ApiError::internal(format!("Attachment write task failed: {e}")))?
    .map_err(|e| ApiError::internal(format!("Failed to persist attachment: {e}")))?;

    Ok((
        StatusCode::CREATED,
        Json(UploadedAttachmentResp {
            path: eliv_core::config::normalize_path(&dest),
            filename: safe_name,
            size_bytes,
            mime_type,
        }),
    ))
}

fn sanitize_attachment_filename(raw: &str) -> String {
    let base = std::path::Path::new(raw.trim())
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("attachment.bin");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('.');
    if trimmed.is_empty() {
        "attachment.bin".to_string()
    } else if trimmed.len() > 120 {
        trimmed[..120].to_string()
    } else {
        trimmed.to_string()
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct WorkflowStatusResp {
    pub configured: bool,
    pub has_backends: bool,
    pub has_bindings: bool,
    pub has_runs: bool,
    pub has_custom_templates: bool,
    pub active_runs: usize,
    pub pending_approvals: usize,
    pub spent_today_cents: i64,
    pub gh_status: String,
    pub ui_token_required: bool,
}

pub(crate) async fn get_workflow_status(
    State(state): State<Arc<AppState>>,
) -> Result<Json<WorkflowStatusResp>, ApiError> {
    let backends = state.db.list_api_backends().map_err(map_core_err)?;
    let bindings = state.db.list_project_workflows(None).map_err(map_core_err)?;
    let templates = state.db.list_workflow_templates().map_err(map_core_err)?;
    let recent_runs = state
        .db
        .list_workflow_runs(&WorkflowRunListQuery {
            limit: Some(50),
            ..Default::default()
        })
        .map_err(map_core_err)?;
    let pending = state
        .db
        .list_workflow_approvals(Some(WorkflowApprovalStatus::Pending))
        .map_err(map_core_err)?;
    let now = eliv_core::types::now_ms();
    let day_start = now - now.rem_euclid(MS_PER_DAY_STATUS);
    let spent_today_cents = state
        .db
        .workflow_spend_cents_since(day_start)
        .map_err(map_core_err)?;

    let has_backends = !backends.is_empty();
    let has_bindings = !bindings.is_empty();
    let has_runs = !recent_runs.is_empty();
    let has_custom_templates = templates.iter().any(|t| !t.builtin);
    let active_runs = recent_runs
        .iter()
        .filter(|r| matches!(r.status, WorkflowRunStatus::Queued | WorkflowRunStatus::Running))
        .count();
    let gh_status = match state.prs.cached_gh_status() {
        Some(eliv_core::github::GhStatus::Ready) => "ready",
        Some(eliv_core::github::GhStatus::NotFound) => "not_found",
        Some(eliv_core::github::GhStatus::NotLoggedIn) => "not_logged_in",
        None => "unknown",
    }
    .to_string();

    Ok(Json(WorkflowStatusResp {
        configured: has_backends || has_bindings || has_runs || has_custom_templates,
        has_backends,
        has_bindings,
        has_runs,
        has_custom_templates,
        active_runs,
        pending_approvals: pending.len(),
        spent_today_cents,
        gh_status,
        ui_token_required: true,
    }))
}

const MAX_WEBHOOK_BODY_BYTES: usize = 1024 * 1024;

/// Local HMAC-SHA256 authenticated webhook receiver (`POST /api/webhooks/{binding_id}`)
/// supporting both `github.trigger.pr_event` (e.g. via `gh webhook forward`) and generic
/// `trigger.webhook` automations.
pub(crate) async fn receive_workflow_webhook(
    State(state): State<Arc<AppState>>,
    Path(binding_id): Path<String>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    if body.len() > MAX_WEBHOOK_BODY_BYTES {
        return Err(ApiError::bad_request("Webhook body exceeds 1 MiB limit"));
    }

    let binding = state
        .db
        .get_project_workflow(&binding_id)
        .map_err(map_core_err)?
        .ok_or_else(|| ApiError::not_found(format!("Workflow binding '{binding_id}' not found")))?;
    if !binding.enabled {
        return Err(ApiError::forbidden("Workflow binding is disabled"));
    }

    let tpl = state
        .db
        .get_workflow_template(&binding.template_id)
        .map_err(map_core_err)?
        .ok_or_else(|| ApiError::not_found("Workflow template not found"))?;
    let graph = WorkflowGraph::from_json_str(&tpl.graph_json)
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let trigger_node = graph
        .nodes
        .iter()
        .find(|n| matches!(n.kind.as_str(), "github.trigger.pr_event" | "trigger.webhook"))
        .ok_or_else(|| {
            ApiError::forbidden("Workflow binding template does not declare a webhook trigger node")
        })?;

    let param_str = |key: &str| -> Option<String> {
        binding
            .params
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                trigger_node
                    .config
                    .get(key)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .map(str::to_string)
    };
    let param_bool = |key: &str| -> Option<bool> {
        binding
            .params
            .get(key)
            .and_then(Value::as_bool)
            .or_else(|| trigger_node.config.get(key).and_then(Value::as_bool))
    };

    let secret_ref = param_str("secret_ref").ok_or_else(|| {
        ApiError::forbidden("Webhook trigger requires a configured HMAC secret_ref")
    })?;
    let secrets = state.secrets.clone();
    let secret_ref_task = secret_ref.clone();
    let secret_value = tokio::task::spawn_blocking(move || {
        let mut scrubber = SecretScrubber::new();
        secrets.resolve_ref(&secret_ref_task, &mut scrubber)
    })
    .await
    .map_err(|e| ApiError::internal(format!("Secret lookup failed: {e}")))?
    .map_err(|_| ApiError::forbidden("Webhook HMAC secret could not be resolved"))?;

    let sig_header_name = param_str("signature_header")
        .unwrap_or_else(|| "X-Hub-Signature-256".to_string());
    let sig_value = headers
        .get(sig_header_name.as_str())
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !verify_hmac_sha256_header(secret_value.as_bytes(), &body, sig_value) {
        return Err(ApiError::unauthorized("Invalid or missing webhook HMAC signature"));
    }

    let json_body: Value = serde_json::from_slice(&body)
        .map_err(|e| ApiError::bad_request(format!("Webhook body must be valid JSON: {e}")))?;

    let dedup_header_name =
        param_str("dedup_header").unwrap_or_else(|| "X-GitHub-Delivery".to_string());
    let delivery_id = headers
        .get(dedup_header_name.as_str())
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if let Some(ref did) = delivery_id {
        let cursor_key = format!("wh:{did}");
        if state
            .db
            .get_trigger_cursor(&binding.id, &cursor_key)
            .map_err(map_core_err)?
            .is_some()
        {
            return Ok((
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "duplicate",
                    "delivery_id": did,
                })),
            ));
        }
    }

    let (trigger_summary, trigger_payload) = if trigger_node.kind == "github.trigger.pr_event" {
        let gh_event = headers
            .get("x-github-event")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .unwrap_or("");
        if gh_event.eq_ignore_ascii_case("ping") {
            return Ok((StatusCode::OK, Json(serde_json::json!({ "status": "pong" }))));
        }
        if !gh_event.eq_ignore_ascii_case("pull_request") {
            return Ok((
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "ignored",
                    "reason": "unsupported_event",
                    "event": gh_event,
                })),
            ));
        }
        let mut ev = ParsedGithubPrEvent::from_webhook_json(&json_body)
            .map_err(ApiError::bad_request)?;
        let repo_filter = param_str("repo");
        let actions_csv = param_str("actions");
        let ignore_drafts = param_bool("ignore_drafts").unwrap_or(true);
        let base_branch = param_str("base_branch");
        if let Some(reason) = ev.check_filters(
            repo_filter.as_deref(),
            actions_csv.as_deref(),
            ignore_drafts,
            base_branch.as_deref(),
        ) {
            return Ok((
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "filtered",
                    "reason": reason,
                })),
            ));
        }
        if ev.files.is_empty() && !ev.repo.is_empty() && !cfg!(test) {
            let repo_c = ev.repo.clone();
            let pr_num = ev.number;
            if let Ok(Some(files)) = tokio::task::spawn_blocking(move || {
                crate::workflow_triggers::fetch_single_pr_files(&repo_c, pr_num)
            })
            .await
            {
                ev.files = files;
            }
        }
        let summary = format!("PR #{}: {} ({})", ev.number, ev.title, ev.action);
        (summary, ev.into_trigger_payload())
    } else {
        let mut safe_headers = serde_json::Map::new();
        let sig_lower = sig_header_name.to_ascii_lowercase();
        for (name, value) in &headers {
            let key = name.as_str().to_ascii_lowercase();
            if matches!(
                key.as_str(),
                "authorization" | "cookie" | "x-eliv-ui-token"
            ) || key == sig_lower
            {
                continue;
            }
            if let Ok(s) = value.to_str() {
                safe_headers.insert(key, Value::String(s.to_string()));
            }
        }
        (
            format!("{} (webhook)", binding.name),
            serde_json::json!({
                "headers": Value::Object(safe_headers),
                "payload": json_body,
            }),
        )
    };

    if let Some(ref did) = delivery_id {
        let _ = state.db.upsert_trigger_cursor(UpsertTriggerCursor {
            binding_id: binding.id.clone(),
            dedup_key: format!("wh:{did}"),
            state: TriggerCursorState::Fired,
            payload: Some(serde_json::json!({ "summary": trigger_summary })),
        });
    }

    let run = state
        .workflows
        .start_run(
            Arc::clone(&state),
            StartRunRequest {
                template_id: None,
                binding_id: Some(binding.id.clone()),
                project_id: binding.project_id.clone(),
                trigger_kind: Some(WorkflowTriggerKind::Webhook),
                trigger_summary: Some(trigger_summary),
                trigger_payload,
                attachments: vec![],
                dry_run: false,
                simulations: BTreeMap::new(),
                wait: false,
            },
        )
        .await?;

    Ok((
        StatusCode::ACCEPTED,
        Json(serde_json::json!({
            "status": "triggered",
            "run_id": run.id,
        })),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routes::{UI_TOKEN_HEADER, router};
    use axum::body::Body;
    use axum::http::{Method, Request};
    use eliv_core::config::ElivConfig;
    use eliv_core::db::Db;
    use eliv_core::workflows::{
        NewWorkflowApproval, NewWorkflowRun, NewWorkflowRunStep, WorkflowStepStatus,
        WorkflowTriggerKind,
    };
    use eliv_pty::PtyManager;
    use serde_json::json;
    use std::path::PathBuf;
    use tower::ServiceExt;

    fn test_state() -> Arc<AppState> {
        let db = Db::open_in_memory().unwrap();
        let state = AppState::new(
            ElivConfig::default(),
            PathBuf::from("config.toml"),
            std::env::temp_dir(),
            None,
            db,
            PtyManager::new(1024),
            "http://127.0.0.1:7420".to_string(),
        )
        .with_memory_secrets();
        Arc::new(state)
    }

    fn req_builder(method: Method, uri: &str, token: Option<&str>, body: Option<Value>) -> Request<Body> {
        let mut b = Request::builder()
            .method(method)
            .uri(uri)
            .header("host", "127.0.0.1:7420");
        if let Some(tok) = token {
            b = b.header(UI_TOKEN_HEADER, tok);
        }
        if let Some(val) = body {
            b.header("content-type", "application/json")
                .body(Body::from(val.to_string()))
                .unwrap()
        } else {
            b.body(Body::empty()).unwrap()
        }
    }

    #[tokio::test]
    async fn privileged_workflow_and_secret_endpoints_enforce_ui_token_boundary() {
        let state = test_state();
        let token = state.ui_token.clone();
        let app = router(Arc::clone(&state), None);

        // 1. Rogue agent without X-Eliv-Ui-Token is rejected across secrets, backends, templates, and approvals.
        for (method, uri, body) in [
            (Method::GET, "/api/secrets", None),
            (Method::PUT, "/api/secrets/anthropic", Some(json!({ "value": "sk-ant-test-1234567890" }))),
            (
                Method::POST,
                "/api/api-backends",
                Some(json!({
                    "name": "local-llm",
                    "kind": "openai_compatible",
                    "base_url": "http://127.0.0.1:8000",
                    "default_model": "qwen3-coder"
                })),
            ),
            (
                Method::POST,
                "/api/workflows/templates",
                Some(json!({
                    "name": "Demo",
                    "graph": { "schema_version": 1, "id": "d", "name": "Demo", "nodes": [], "edges": [] }
                })),
            ),
            (
                Method::POST,
                "/api/workflows/approvals/appr-1/decide",
                Some(json!({ "status": "approved" })),
            ),
        ] {
            let resp = app
                .clone()
                .oneshot(req_builder(method.clone(), uri, None, body.clone()))
                .await
                .unwrap();
            assert_eq!(
                resp.status(),
                StatusCode::FORBIDDEN,
                "{method} {uri} must reject requests missing X-Eliv-Ui-Token"
            );

            let bad_tok = app
                .clone()
                .oneshot(req_builder(method.clone(), uri, Some("wrong-token"), body))
                .await
                .unwrap();
            assert_eq!(
                bad_tok.status(),
                StatusCode::FORBIDDEN,
                "{method} {uri} must reject invalid X-Eliv-Ui-Token"
            );
        }

        // 2. Authentic UI session with X-Eliv-Ui-Token succeeds for secret, backend, template, and approval.
        let put_secret = app
            .clone()
            .oneshot(req_builder(
                Method::PUT,
                "/api/secrets/local_api_key",
                Some(&token),
                Some(json!({ "value": "secret-local-value-9999" })),
            ))
            .await
            .unwrap();
        assert_eq!(put_secret.status(), StatusCode::OK);
        let secret_bytes = axum::body::to_bytes(put_secret.into_body(), 16 * 1024)
            .await
            .unwrap();
        let secret_text = String::from_utf8_lossy(&secret_bytes);
        assert!(secret_text.contains("local_api_key"));
        assert!(!secret_text.contains("secret-local-value-9999"));

        let post_backend = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                "/api/api-backends",
                Some(&token),
                Some(json!({
                    "name": "local-llm",
                    "kind": "openai_compatible",
                    "base_url": "http://127.0.0.1:8000",
                    "secret_ref": "{{secret.local_api_key}}",
                    "default_model": "qwen3-coder-32b",
                    "models": ["qwen3-coder-32b", "qwen2.5-vl-72b"],
                    "provider_config": { "reasoning_effort": "medium" }
                })),
            ))
            .await
            .unwrap();
        assert_eq!(post_backend.status(), StatusCode::CREATED);
        let created_bytes = axum::body::to_bytes(post_backend.into_body(), 16 * 1024)
            .await
            .unwrap();
        let created_backend: ApiBackendRecord = serde_json::from_slice(&created_bytes).unwrap();
        assert_eq!(
            created_backend.provider_config.get("reasoning_effort"),
            Some(&json!("medium"))
        );

        // 3. Live catalog dynamically populates `eliv.model` and exposes `api_providers` without requiring UI token.
        let cat_resp = app
            .clone()
            .oneshot(req_builder(Method::GET, "/api/workflows/catalog", None, None))
            .await
            .unwrap();
        assert_eq!(cat_resp.status(), StatusCode::OK);
        let cat_bytes = axum::body::to_bytes(cat_resp.into_body(), 256 * 1024)
            .await
            .unwrap();
        let catalog: WorkflowCatalogSnapshot = serde_json::from_slice(&cat_bytes).unwrap();
        assert_eq!(catalog.api_providers.len(), 5);

        // 3b. Node presets enforce UI token on mutations and round-trip cleanly.
        let preset_unauth = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                "/api/workflows/presets",
                None,
                Some(json!({ "name": "Unauth", "nodes": [{ "id": "n1" }], "edges": [] })),
            ))
            .await
            .unwrap();
        assert_eq!(preset_unauth.status(), StatusCode::FORBIDDEN);

        let preset_create = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                "/api/workflows/presets",
                Some(&token),
                Some(json!({
                    "name": "Reviewer Pair",
                    "description": "Agent + GitHub read",
                    "nodes": [{ "id": "a1", "kind": "agent", "label": "Review" }],
                    "edges": []
                })),
            ))
            .await
            .unwrap();
        assert_eq!(preset_create.status(), StatusCode::CREATED);
        let created_preset: WorkflowPresetRecord = serde_json::from_slice(
            &axum::body::to_bytes(preset_create.into_body(), 16 * 1024)
                .await
                .unwrap(),
        )
        .unwrap();
        let preset_list = app
            .clone()
            .oneshot(req_builder(Method::GET, "/api/workflows/presets", None, None))
            .await
            .unwrap();
        assert_eq!(preset_list.status(), StatusCode::OK);
        let listed_presets: Vec<WorkflowPresetRecord> = serde_json::from_slice(
            &axum::body::to_bytes(preset_list.into_body(), 32 * 1024)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(listed_presets.len(), 1);
        assert_eq!(listed_presets[0].id, created_preset.id);

        let preset_del = app
            .clone()
            .oneshot(req_builder(
                Method::DELETE,
                &format!("/api/workflows/presets/{}", created_preset.id),
                Some(&token),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(preset_del.status(), StatusCode::NO_CONTENT);
        assert!(catalog.api_providers.iter().any(|p| p.id == "anthropic_messages"));

        let prov_resp = app
            .clone()
            .oneshot(req_builder(Method::GET, "/api/api-backends/providers", None, None))
            .await
            .unwrap();
        assert_eq!(prov_resp.status(), StatusCode::OK);
        let prov_bytes = axum::body::to_bytes(prov_resp.into_body(), 64 * 1024)
            .await
            .unwrap();
        let providers: Vec<ApiProviderDescriptor> = serde_json::from_slice(&prov_bytes).unwrap();
        assert_eq!(providers.len(), 5);
        let model_type = catalog
            .types
            .iter()
            .find(|t| t.id == TYPE_ELIV_MODEL)
            .expect("eliv.model type");
        match &model_type.kind {
            eliv_workflow::TypeKind::DynamicEnum { options, .. } => {
                assert!(options.iter().any(|o| o.value == "qwen3-coder-32b"));
                assert!(options.iter().any(|o| o.value == "qwen2.5-vl-72b"));
            }
            other => panic!("expected DynamicEnum, got {other:?}"),
        }

        // 4. Approval decision succeeds with UI token on a real pending approval.
        let run = state
            .db
            .create_workflow_run(NewWorkflowRun {
                id: "run-1".into(),
                binding_id: None,
                template_id: "tpl-1".into(),
                project_id: None,
                trigger_kind: WorkflowTriggerKind::Action,
                trigger_summary: "test".into(),
                trigger_payload: json!({}),
                attachments: vec![],
                dry_run: false,
                status: WorkflowRunStatus::WaitingApproval,
                graph_snapshot: "{}".into(),
            })
            .unwrap();
        let step = state
            .db
            .create_workflow_run_step(NewWorkflowRunStep {
                run_id: run.id.clone(),
                node_id: "gate_1".into(),
                node_kind: "gate.approval".into(),
                attempt: 1,
                status: WorkflowStepStatus::WaitingApproval,
                input: None,
                session_id: None,
            })
            .unwrap();
        state
            .db
            .create_workflow_approval(NewWorkflowApproval {
                id: "appr-live".into(),
                run_id: run.id,
                step_id: step.id,
                node_id: "gate_1".into(),
                title: "Approve PR".into(),
                action_kind: "gate".into(),
                preview: json!({ "body": "LGTM" }),
            })
            .unwrap();

        let decide_ok = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                "/api/workflows/approvals/appr-live/decide",
                Some(&token),
                Some(json!({ "status": "approved", "edited_payload": { "body": "LGTM!" } })),
            ))
            .await
            .unwrap();
        assert_eq!(decide_ok.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn end_to_end_direct_api_run_pauses_at_gate_resumes_without_rerunning_and_gates_agent_invoke() {
        use eliv_workflow::{ApiHttpTransport, BoxFuture};
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct MockLlm(Arc<AtomicUsize>);
        impl ApiHttpTransport for MockLlm {
            fn post_json<'a>(
                &'a self,
                _url: &'a str,
                _headers: &'a [(String, String)],
                body: &'a Value,
            ) -> BoxFuture<'a, Result<(u16, String), String>> {
                let n = self.0.fetch_add(1, Ordering::SeqCst);
                let body_str = body.to_string();
                Box::pin(async move {
                    let resp = match n {
                        0 => json!({
                            "stop_reason": "tool_use",
                            "content": [{
                                "type": "tool_use",
                                "id": "tu_1",
                                "name": "read_file",
                                "input": { "path": "README.md" }
                            }],
                            "usage": { "input_tokens": 100, "output_tokens": 25 }
                        }),
                        _ => {
                            assert!(body_str.contains("hello-eliv-workflow"));
                            json!({
                                "stop_reason": "tool_use",
                                "content": [{
                                    "type": "tool_use",
                                    "id": "tu_2",
                                    "name": "emit_outcome",
                                    "input": {
                                        "port": "ready",
                                        "payload": { "summary": "Verified README content" }
                                    }
                                }],
                                "usage": { "input_tokens": 150, "output_tokens": 30 }
                            })
                        }
                    };
                    Ok((200, resp.to_string()))
                })
            }
        }

        let ws = std::env::temp_dir().join(format!(
            "eliv-server-wf-e2e-{}",
            ulid::Ulid::new().to_string().to_lowercase()
        ));
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::write(ws.join("README.md"), "# Demo\nhello-eliv-workflow\n").unwrap();

        let llm_calls = Arc::new(AtomicUsize::new(0));
        let db = Db::open_in_memory().unwrap();
        let proj = db
            .upsert_project("demo", "Demo", &ws.to_string_lossy(), None)
            .unwrap();
        let state = Arc::new(
            AppState::new(
                ElivConfig::default(),
                PathBuf::from("config.toml"),
                std::env::temp_dir(),
                None,
                db,
                PtyManager::new(1024),
                "http://127.0.0.1:7420".to_string(),
            )
            .with_memory_secrets()
            .with_workflow_api_transport(Arc::new(MockLlm(Arc::clone(&llm_calls)))),
        );
        let token = state.ui_token.clone();
        let app = router(Arc::clone(&state), None);

        // Configure secret + Anthropic backend + template + binding
        state
            .secrets
            .set_secret(&state.db, "ant_key", "sk-ant-test-99999")
            .unwrap();
        let b_resp = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                "/api/api-backends",
                Some(&token),
                Some(json!({
                    "name": "anthropic-test",
                    "kind": "anthropic_messages",
                    "secret_ref": "{{secret.ant_key}}",
                    "default_model": "claude-sonnet-4-6"
                })),
            ))
            .await
            .unwrap();
        assert_eq!(b_resp.status(), StatusCode::CREATED);

        let graph = json!({
            "schema_version": 1,
            "id": "e2e-review",
            "name": "E2E Review",
            "nodes": [
                { "id": "trig", "kind": "trigger.action", "label": "Start", "config": {} },
                { "id": "tool_fs", "kind": "tool.builtin", "label": "fs.workspace", "config": { "tool": "fs.workspace" } },
                {
                    "id": "agent_1",
                    "kind": "agent",
                    "label": "Reader",
                    "config": {
                        "runner": "direct_api",
                        "backend": "anthropic-test",
                        "instructions": "Read README.md and report",
                        "outputs": [{
                            "port": "ready",
                            "label": "Ready",
                            "schema": { "type": "object", "required": ["summary"] }
                        }]
                    }
                },
                {
                    "id": "gate_1",
                    "kind": "gate.approval",
                    "label": "Confirm Notify",
                    "config": { "title": "Send notification?", "payload": { "msg": "{{agent_1.ready.summary}}" } }
                },
                {
                    "id": "notify_1",
                    "kind": "notify.eliv",
                    "label": "Notify",
                    "config": { "title": "Done", "message": "{{gate_1.payload.msg}}" }
                }
            ],
            "edges": [
                { "id": "e1", "kind": "flow", "from": "trig", "from_port": "out", "to": "agent_1", "to_port": "entry" },
                { "id": "e2", "kind": "tool", "from": "tool_fs", "from_port": "tool", "to": "agent_1", "to_port": "tools" },
                { "id": "e3", "kind": "flow", "from": "agent_1", "from_port": "ready", "to": "gate_1", "to_port": "in" },
                { "id": "e4", "kind": "flow", "from": "gate_1", "from_port": "approved", "to": "notify_1", "to_port": "in" }
            ]
        });
        let tpl_resp = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                "/api/workflows/templates",
                Some(&token),
                Some(json!({ "id": "tpl-e2e", "name": "E2E Review", "graph": graph })),
            ))
            .await
            .unwrap();
        assert_eq!(tpl_resp.status(), StatusCode::CREATED);

        // Create a non-agent-callable binding -> agent invoke must be 403 Forbidden!
        let bind_resp = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                "/api/workflows/bindings",
                Some(&token),
                Some(json!({
                    "id": "bind-e2e",
                    "project_id": proj.id,
                    "template_id": "tpl-e2e",
                    "name": "Demo E2E",
                    "agent_callable": false
                })),
            ))
            .await
            .unwrap();
        assert_eq!(bind_resp.status(), StatusCode::CREATED);

        let blocked_invoke = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                "/api/workflows/bindings/bind-e2e/invoke",
                None,
                Some(json!({ "input": {}, "wait": true })),
            ))
            .await
            .unwrap();
        assert_eq!(blocked_invoke.status(), StatusCode::FORBIDDEN);

        // Start run with UI token -> runs Direct API agent (2 LLM turns), then pauses at gate_1!
        let run_resp = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                "/api/workflows/runs",
                Some(&token),
                Some(json!({
                    "binding_id": "bind-e2e",
                    "trigger_payload": { "notes": "check readme" },
                    "wait": true
                })),
            ))
            .await
            .unwrap();
        assert_eq!(run_resp.status(), StatusCode::CREATED);
        let run_bytes = axum::body::to_bytes(run_resp.into_body(), 64 * 1024).await.unwrap();
        let run_rec: WorkflowRunRecord = serde_json::from_slice(&run_bytes).unwrap();
        assert_eq!(run_rec.status, WorkflowRunStatus::WaitingApproval);
        assert_eq!(llm_calls.load(Ordering::SeqCst), 2);
        assert_eq!(run_rec.total_input_tokens, 250);
        assert_eq!(run_rec.total_output_tokens, 55);

        // Approve gate_1 with UI token and wait=true -> resumes run to Succeeded WITHOUT calling LLM again!
        let pending = state
            .db
            .list_workflow_approvals(Some(WorkflowApprovalStatus::Pending))
            .unwrap();
        assert_eq!(pending.len(), 1);
        let appr_id = pending[0].id.clone();

        let decide_resp = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                &format!("/api/workflows/approvals/{appr_id}/decide"),
                Some(&token),
                Some(json!({
                    "status": "approved",
                    "edited_payload": { "msg": "Human approved README summary" },
                    "wait": true
                })),
            ))
            .await
            .unwrap();
        assert_eq!(decide_resp.status(), StatusCode::OK);

        let final_run = state.db.get_workflow_run(&run_rec.id).unwrap().unwrap();
        assert_eq!(final_run.status, WorkflowRunStatus::Succeeded);
        // Zero extra LLM calls on resume!
        assert_eq!(llm_calls.load(Ordering::SeqCst), 2);

        let _ = std::fs::remove_dir_all(&ws);
    }

    #[tokio::test]
    async fn workflow_status_attachments_and_command_action_work_end_to_end() {
        use base64::Engine as _;

        let data_dir = std::env::temp_dir().join(format!("eliv-wf-1d-{}", ulid::Ulid::new()));
        std::fs::create_dir_all(&data_dir).unwrap();
        let db = Db::open_in_memory().unwrap();
        crate::workflow_triggers::seed_builtin_templates(&db);
        let state = Arc::new(
            AppState::new(
                ElivConfig::default(),
                data_dir.join("config.toml"),
                data_dir.clone(),
                None,
                db,
                PtyManager::new(1024),
                "http://127.0.0.1:7420".to_string(),
            )
            .with_memory_secrets(),
        );
        let token = state.ui_token.clone();
        let app = router(Arc::clone(&state), None);

        // Fresh status with only built-in templates reports configured=false (zero-chrome default!).
        let st_resp = app
            .clone()
            .oneshot(req_builder(Method::GET, "/api/workflows/status", None, None))
            .await
            .unwrap();
        assert_eq!(st_resp.status(), StatusCode::OK);
        let st_json: Value = serde_json::from_slice(
            &axum::body::to_bytes(st_resp.into_body(), 16 * 1024).await.unwrap(),
        )
        .unwrap();
        assert_eq!(st_json["configured"], false);
        assert_eq!(st_json["pending_approvals"], 0);

        // Attachment upload enforces UI token and persists safely.
        let unauth_att = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                "/api/workflows/attachments",
                None,
                Some(json!({
                    "filename": "../evil.png",
                    "content_base64": base64::engine::general_purpose::STANDARD.encode(b"pngdata")
                })),
            ))
            .await
            .unwrap();
        assert_eq!(unauth_att.status(), StatusCode::FORBIDDEN);

        let auth_att = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                "/api/workflows/attachments",
                Some(&token),
                Some(json!({
                    "filename": "../screen 1.png",
                    "content_base64": base64::engine::general_purpose::STANDARD.encode(b"pngdata")
                })),
            ))
            .await
            .unwrap();
        assert_eq!(auth_att.status(), StatusCode::CREATED);
        let att_json: Value = serde_json::from_slice(
            &axum::body::to_bytes(auth_att.into_body(), 16 * 1024).await.unwrap(),
        )
        .unwrap();
        assert_eq!(att_json["filename"], "screen_1.png");
        let saved_path = att_json["path"].as_str().unwrap();
        assert!(std::path::Path::new(saved_path).is_file());

        // action.command runs deterministically and routes pass/fail cleanly.
        let graph = json!({
            "schema_version": 1,
            "id": "cmd-test",
            "name": "Cmd Test",
            "nodes": [
                { "id": "t", "kind": "trigger.action", "label": "Start", "config": {} },
                {
                    "id": "cmd",
                    "kind": "action.command",
                    "label": "Echo",
                    "config": {
                        "command": "echo hello-workflow",
                        "read_only": true,
                        "require_approval": false
                    }
                },
                {
                    "id": "n_ok",
                    "kind": "notify.eliv",
                    "label": "Passed",
                    "config": { "title": "Passed", "message": "{{cmd.stdout}}", "tone": "success" }
                }
            ],
            "edges": [
                { "id": "e1", "kind": "flow", "from": "t", "from_port": "out", "to": "cmd", "to_port": "in" },
                { "id": "e2", "kind": "flow", "from": "cmd", "from_port": "pass", "to": "n_ok", "to_port": "in" }
            ]
        });
        let tpl_resp = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                "/api/workflows/templates",
                Some(&token),
                Some(json!({ "id": "tpl-cmd", "name": "Cmd Test", "graph": graph })),
            ))
            .await
            .unwrap();
        assert_eq!(tpl_resp.status(), StatusCode::CREATED);

        let run_resp = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                "/api/workflows/runs",
                Some(&token),
                Some(json!({ "template_id": "tpl-cmd", "wait": true })),
            ))
            .await
            .unwrap();
        assert_eq!(run_resp.status(), StatusCode::CREATED);
        let run_rec: WorkflowRunRecord = serde_json::from_slice(
            &axum::body::to_bytes(run_resp.into_body(), 32 * 1024).await.unwrap(),
        )
        .unwrap();
        assert_eq!(run_rec.status, WorkflowRunStatus::Succeeded);
        let steps = state.db.list_workflow_run_steps(&run_rec.id).unwrap();
        let cmd_step = steps.iter().find(|s| s.node_id == "cmd").unwrap();
        assert_eq!(cmd_step.selected_ports, vec!["pass"]);
        assert!(
            cmd_step
                .output
                .as_ref()
                .and_then(|o| o.get("stdout"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .contains("hello-workflow")
        );

        let _ = std::fs::remove_dir_all(&data_dir);
    }

    #[tokio::test]
    async fn webhook_endpoint_verifies_hmac_dedups_and_triggers_github_pr_event() {
        let state = test_state();
        let token = state.ui_token.clone();
        let app = router(Arc::clone(&state), None);
        let secret = "super-secret-webhook-key";
        state
            .secrets
            .set_secret(&state.db, "GITHUB_WEBHOOK_SECRET", secret)
            .unwrap();

        let graph = json!({
            "schema_version": 1,
            "id": "wh-pr-test",
            "name": "Webhook PR Test",
            "nodes": [
                {
                    "id": "trig",
                    "kind": "github.trigger.pr_event",
                    "label": "PR Event",
                    "config": {
                        "repo": "owner/eliv",
                        "actions": "opened,synchronize",
                        "ignore_drafts": true,
                        "secret_ref": "{{secret.GITHUB_WEBHOOK_SECRET}}"
                    }
                },
                {
                    "id": "n1",
                    "kind": "notify.eliv",
                    "label": "Notify",
                    "config": { "title": "PR #{{trig.number}}", "message": "{{trig.title}}", "tone": "info" }
                }
            ],
            "edges": [
                { "id": "e1", "kind": "flow", "from": "trig", "from_port": "out", "to": "n1", "to_port": "in" }
            ]
        });
        let tpl_resp = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                "/api/workflows/templates",
                Some(&token),
                Some(json!({ "id": "tpl-wh-pr", "name": "Webhook PR Test", "graph": graph })),
            ))
            .await
            .unwrap();
        assert_eq!(tpl_resp.status(), StatusCode::CREATED);

        let bind_resp = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                "/api/workflows/bindings",
                Some(&token),
                Some(json!({
                    "id": "bind-wh-1",
                    "template_id": "tpl-wh-pr",
                    "name": "PR Webhook",
                    "enabled": true
                })),
            ))
            .await
            .unwrap();
        assert_eq!(bind_resp.status(), StatusCode::CREATED);

        let payload_bytes = serde_json::to_vec(&json!({
            "action": "opened",
            "repository": { "full_name": "owner/eliv" },
            "files": ["crates/eliv-server/src/lib.rs"],
            "pull_request": {
                "number": 77,
                "title": "Add webhook receiver",
                "html_url": "https://github.com/owner/eliv/pull/77",
                "draft": false,
                "head": { "sha": "deadbeef", "ref": "feat/wh" },
                "base": { "ref": "main" },
                "user": { "login": "alice" }
            }
        }))
        .unwrap();

        let make_wh_req = |sig: &str, event: &str, delivery: &str, body: Vec<u8>| {
            Request::builder()
                .method(Method::POST)
                .uri("/api/webhooks/bind-wh-1")
                .header("host", "127.0.0.1:7420")
                .header("content-type", "application/json")
                .header("x-hub-signature-256", sig)
                .header("x-github-event", event)
                .header("x-github-delivery", delivery)
                .body(Body::from(body))
                .unwrap()
        };

        // 1. Bad signature -> 401 Unauthorized
        let bad = app
            .clone()
            .oneshot(make_wh_req(
                "sha256=0000000000000000000000000000000000000000000000000000000000000000",
                "pull_request",
                "del-bad",
                payload_bytes.clone(),
            ))
            .await
            .unwrap();
        assert_eq!(bad.status(), StatusCode::UNAUTHORIZED);

        // 2. Valid HMAC ping -> 200 pong
        let ping_body = b"{\"zen\":\"keep it simple\"}".to_vec();
        let ping_sig = format!(
            "sha256={}",
            eliv_workflow::hex_encode(&eliv_workflow::hmac_sha256(secret.as_bytes(), &ping_body))
        );
        let pong = app
            .clone()
            .oneshot(make_wh_req(&ping_sig, "ping", "del-ping", ping_body))
            .await
            .unwrap();
        assert_eq!(pong.status(), StatusCode::OK);

        // 3. Valid pull_request delivery -> 202 Accepted + triggers run
        let valid_sig = format!(
            "sha256={}",
            eliv_workflow::hex_encode(&eliv_workflow::hmac_sha256(
                secret.as_bytes(),
                &payload_bytes
            ))
        );
        let ok = app
            .clone()
            .oneshot(make_wh_req(
                &valid_sig,
                "pull_request",
                "del-77",
                payload_bytes.clone(),
            ))
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::ACCEPTED);
        let ok_json: Value = serde_json::from_slice(
            &axum::body::to_bytes(ok.into_body(), 16 * 1024).await.unwrap(),
        )
        .unwrap();
        let run_id = ok_json["run_id"].as_str().unwrap().to_string();
        assert!(state.db.get_workflow_run(&run_id).unwrap().is_some());

        // 4. Duplicate delivery ID -> 200 duplicate (idempotent!)
        let dup = app
            .clone()
            .oneshot(make_wh_req(
                &valid_sig,
                "pull_request",
                "del-77",
                payload_bytes,
            ))
            .await
            .unwrap();
        assert_eq!(dup.status(), StatusCode::OK);
        let dup_json: Value = serde_json::from_slice(
            &axum::body::to_bytes(dup.into_body(), 16 * 1024).await.unwrap(),
        )
        .unwrap();
        assert_eq!(dup_json["status"], json!("duplicate"));
    }

    #[tokio::test]
    async fn managed_agent_run_restart_resume_and_cancel_end_to_end() {
        use eliv_core::workflows::{
            NewWorkflowRun, NewWorkflowRunStep, WorkflowStepStatus,
        };
        use eliv_workflow::{ApiHttpTransport, BoxFuture, HttpMethod};
        use std::sync::Mutex;

        struct MockManagedTransport {
            events: Arc<Mutex<Vec<(String, String)>>>,
        }

        impl ApiHttpTransport for MockManagedTransport {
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
                _headers: &'a [(String, String)],
                _body: Option<&'a Value>,
            ) -> BoxFuture<'a, Result<(u16, String), String>> {
                self.events
                    .lock()
                    .unwrap()
                    .push((format!("{method:?}"), url.to_string()));
                let resp = if method == HttpMethod::Post && url.ends_with("/v1/sessions") {
                    Ok((
                        200,
                        json!({ "id": "sess_e2e_1", "status": "running" }).to_string(),
                    ))
                } else if method == HttpMethod::Get && url.ends_with("/v1/sessions/sess_e2e_1") {
                    Ok((
                        200,
                        json!({
                            "id": "sess_e2e_1",
                            "status": "idle",
                            "usage": { "input_tokens": 500, "output_tokens": 200, "active_ms": 900_000 }
                        })
                        .to_string(),
                    ))
                } else if method == HttpMethod::Get
                    && url.ends_with("/v1/sessions/sess_e2e_1/events")
                {
                    Ok((
                        200,
                        json!({
                            "data": [{
                                "type": "agent.message",
                                "content": [{
                                    "type": "text",
                                    "text": "```json\n{\"port\":\"done\",\"payload\":{\"summary\":\"Managed run succeeded\"},\"summary\":\"Managed run succeeded\"}\n```"
                                }]
                            }]
                        })
                        .to_string(),
                    ))
                } else if method == HttpMethod::Post
                    && url.ends_with("/v1/sessions/sess_e2e_1/archive")
                {
                    Ok((200, json!({ "status": "archived" }).to_string()))
                } else if method == HttpMethod::Get
                    && url.ends_with("/v1beta/interactions/v1_boot_resume")
                {
                    Ok((
                        200,
                        json!({
                            "id": "v1_boot_resume",
                            "status": "completed",
                            "output_text": "Resumed after daemon reboot"
                        })
                        .to_string(),
                    ))
                } else if method == HttpMethod::Post
                    && url.ends_with("/v1beta/interactions/v1_cancel_target/cancel")
                {
                    Ok((200, json!({ "status": "cancelled" }).to_string()))
                } else {
                    Err(format!("unexpected mock request: {method:?} {url}"))
                };
                Box::pin(async move { resp })
            }
        }

        let events = Arc::new(Mutex::new(Vec::new()));
        let db = Db::open_in_memory().unwrap();
        let state = Arc::new(
            AppState::new(
                ElivConfig::default(),
                PathBuf::from("config.toml"),
                std::env::temp_dir(),
                None,
                db,
                PtyManager::new(1024),
                "http://127.0.0.1:7420".to_string(),
            )
            .with_memory_secrets()
            .with_workflow_api_transport(Arc::new(MockManagedTransport {
                events: Arc::clone(&events),
            })),
        );
        let token = state.ui_token.clone();
        let app = router(Arc::clone(&state), None);

        // Store mock secrets in memory keyring
        state
            .secrets
            .set_secret(&state.db, "managed_anth", "sk-ant-managed-e2e-key")
            .unwrap();
        state
            .secrets
            .set_secret(&state.db, "managed_gem", "AIza-managed-e2e-key")
            .unwrap();

        // 1. Create Claude Managed backend + verify provider cost_notice metadata
        let providers_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/api-backends/providers")
                    .header("host", "127.0.0.1:7420")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(providers_resp.status(), StatusCode::OK);
        let providers_json: Value = serde_json::from_slice(
            &axum::body::to_bytes(providers_resp.into_body(), 128 * 1024)
                .await
                .unwrap(),
        )
        .unwrap();
        let claude_desc = providers_json
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == "claude_managed")
            .expect("claude_managed descriptor");
        assert!(claude_desc["cost_notice"]["active_session_hour_usd"].as_f64().unwrap() > 0.0);

        let mut claude_cfg = BTreeMap::new();
        claude_cfg.insert("agent_id".into(), json!("agent_01e2e"));
        state
            .db
            .create_api_backend(eliv_core::workflows::NewApiBackend {
                id: "bk-claude-mgd".into(),
                name: "Claude Cloud".into(),
                kind: ApiBackendKind::ClaudeManaged,
                base_url: None,
                secret_ref: Some("{{secret.managed_anth}}".into()),
                default_model: Some("claude-sonnet-4-6".into()),
                models: vec![],
                max_concurrent: 2,
                daily_spend_cap_cents: None,
                pricing: BTreeMap::new(),
                provider_config: claude_cfg,
            })
            .unwrap();

        let gemini_bk = state
            .db
            .create_api_backend(eliv_core::workflows::NewApiBackend {
                id: "bk-gemini-mgd".into(),
                name: "Gemini Cloud".into(),
                kind: ApiBackendKind::GeminiManaged,
                base_url: None,
                secret_ref: Some("{{secret.managed_gem}}".into()),
                default_model: Some("gemini-2.5-pro".into()),
                models: vec![],
                max_concurrent: 2,
                daily_spend_cap_cents: None,
                pricing: BTreeMap::new(),
                provider_config: BTreeMap::new(),
            })
            .unwrap();

        let claude_graph = json!({
            "schema_version": 1,
            "id": "g-mgd-claude",
            "name": "Managed Claude",
            "nodes": [
                { "id": "trig", "kind": "trigger.action", "label": "Start", "config": {} },
                {
                    "id": "ag",
                    "kind": "agent",
                    "label": "Cloud Claude",
                    "config": {
                        "runner": "managed_agent",
                        "backend": "Claude Cloud",
                        "instructions": "Summarize",
                        "outputs": [{ "port": "done", "label": "Done" }]
                    }
                }
            ],
            "edges": [
                { "id": "e1", "kind": "flow", "from": "trig", "from_port": "out", "to": "ag", "to_port": "entry" }
            ]
        });
        state
            .db
            .create_workflow_template(eliv_core::workflows::NewWorkflowTemplate {
                id: "tpl-mgd-claude".into(),
                slug: "mgd-claude".into(),
                name: "Managed Claude".into(),
                description: String::new(),
                graph_json: claude_graph.to_string(),
                schema_version: 1,
                builtin: false,
            })
            .unwrap();

        // 2. Run Claude Managed workflow end-to-end
        let run_resp = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                "/api/workflows/runs",
                Some(&token),
                Some(json!({ "template_id": "tpl-mgd-claude", "wait": true })),
            ))
            .await
            .unwrap();
        let run_status = run_resp.status();
        let run_bytes = axum::body::to_bytes(run_resp.into_body(), 64 * 1024)
            .await
            .unwrap();
        assert_eq!(
            run_status,
            StatusCode::CREATED,
            "unexpected status body: {}",
            String::from_utf8_lossy(&run_bytes)
        );
        let run_rec: WorkflowRunRecord = serde_json::from_slice(&run_bytes).unwrap();
        assert_eq!(run_rec.status, WorkflowRunStatus::Succeeded);
        assert!(run_rec.est_cost_cents >= 2);

        // 3. Restart-safe boot resume for Gemini Managed run (zero duplicate POST /interactions!)
        let gemini_graph = json!({
            "schema_version": 1,
            "id": "g-mgd-gemini",
            "name": "Managed Gemini",
            "nodes": [
                { "id": "trig", "kind": "trigger.action", "label": "Start", "config": {} },
                {
                    "id": "ag",
                    "kind": "agent",
                    "label": "Cloud Gemini",
                    "config": {
                        "runner": "managed_agent",
                        "backend": "Gemini Cloud",
                        "instructions": "Research",
                        "outputs": [{ "port": "done", "label": "Done" }]
                    }
                }
            ],
            "edges": [
                { "id": "e1", "kind": "flow", "from": "trig", "from_port": "out", "to": "ag", "to_port": "entry" }
            ]
        });
        let resumed_run = state
            .db
            .create_workflow_run(NewWorkflowRun {
                id: "run-boot-resume".into(),
                binding_id: None,
                template_id: "tpl-mgd-gemini".into(),
                project_id: None,
                trigger_kind: WorkflowTriggerKind::Action,
                trigger_summary: "Boot Resume Test".into(),
                trigger_payload: json!({}),
                attachments: vec![],
                dry_run: false,
                status: WorkflowRunStatus::Running,
                graph_snapshot: gemini_graph.to_string(),
            })
            .unwrap();
        let trig_step = state
            .db
            .create_workflow_run_step(NewWorkflowRunStep {
                run_id: resumed_run.id.clone(),
                node_id: "trig".into(),
                node_kind: "trigger.action".into(),
                attempt: 1,
                status: WorkflowStepStatus::Succeeded,
                input: None,
                session_id: None,
            })
            .unwrap();
        state
            .db
            .finish_workflow_run_step(
                trig_step.id,
                eliv_core::workflows::FinishWorkflowRunStep {
                    status: Some(WorkflowStepStatus::Succeeded),
                    selected_ports: vec!["out".into()],
                    output: Some(json!({})),
                    ..Default::default()
                },
            )
            .unwrap();
        let ag_step = state
            .db
            .create_workflow_run_step(NewWorkflowRunStep {
                run_id: resumed_run.id.clone(),
                node_id: "ag".into(),
                node_kind: "agent".into(),
                attempt: 1,
                status: WorkflowStepStatus::Running,
                input: Some(json!({ "runner": "managed_agent" })),
                session_id: None,
            })
            .unwrap();
        state
            .db
            .update_workflow_run_step_trace(
                ag_step.id,
                &json!({
                    "runner": "managed_agent",
                    "managed_resumable": true,
                    "backend_id": gemini_bk.id,
                    "remote_id": "v1_boot_resume",
                    "remote_status": "in_progress"
                }),
            )
            .unwrap();

        // Simulate reboot reconciliation + resume
        state.db.reconcile_on_startup().unwrap();
        let after_boot = state
            .db
            .get_workflow_run(&resumed_run.id)
            .unwrap()
            .unwrap();
        assert_eq!(after_boot.status, WorkflowRunStatus::Running);
        state
            .workflows
            .resume_managed_run(Arc::clone(&state), after_boot)
            .await;

        let after_resume = state
            .db
            .get_workflow_run(&resumed_run.id)
            .unwrap()
            .unwrap();
        assert_eq!(after_resume.status, WorkflowRunStatus::Succeeded);
        let resumed_steps = state.db.list_workflow_run_steps(&resumed_run.id).unwrap();
        let ag_done = resumed_steps.iter().find(|s| s.node_id == "ag").unwrap();
        assert_eq!(ag_done.id, ag_step.id, "reused existing step row on resume");
        assert_eq!(ag_done.trace.as_ref().unwrap()["resumed"], true);

        // 4. Cancel endpoint stops orphaned managed remote session and marks run Cancelled
        let cancel_run = state
            .db
            .create_workflow_run(NewWorkflowRun {
                id: "run-cancel-me".into(),
                binding_id: None,
                template_id: "tpl-mgd-gemini".into(),
                project_id: None,
                trigger_kind: WorkflowTriggerKind::Action,
                trigger_summary: "Cancel Test".into(),
                trigger_payload: json!({}),
                attachments: vec![],
                dry_run: false,
                status: WorkflowRunStatus::Running,
                graph_snapshot: gemini_graph.to_string(),
            })
            .unwrap();
        let cancel_step = state
            .db
            .create_workflow_run_step(NewWorkflowRunStep {
                run_id: cancel_run.id.clone(),
                node_id: "ag".into(),
                node_kind: "agent".into(),
                attempt: 1,
                status: WorkflowStepStatus::Running,
                input: None,
                session_id: None,
            })
            .unwrap();
        state
            .db
            .update_workflow_run_step_trace(
                cancel_step.id,
                &json!({
                    "runner": "managed_agent",
                    "managed_resumable": true,
                    "backend_id": gemini_bk.id,
                    "remote_id": "v1_cancel_target",
                    "remote_status": "in_progress"
                }),
            )
            .unwrap();

        let cancel_resp = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                "/api/workflows/runs/run-cancel-me/cancel",
                Some(&token),
                None,
            ))
            .await
            .unwrap();
        let cancel_status = cancel_resp.status();
        let cancel_bytes = axum::body::to_bytes(cancel_resp.into_body(), 64 * 1024)
            .await
            .unwrap();
        assert_eq!(
            cancel_status,
            StatusCode::OK,
            "cancel body: {}",
            String::from_utf8_lossy(&cancel_bytes)
        );
        let cancelled: WorkflowRunRecord = serde_json::from_slice(&cancel_bytes).unwrap();
        assert_eq!(cancelled.status, WorkflowRunStatus::Cancelled);
        assert!(
            events
                .lock()
                .unwrap()
                .iter()
                .any(|(m, u)| m == "Post" && u.ends_with("/v1beta/interactions/v1_cancel_target/cancel")),
            "expected remote cancel call on POST /api/workflows/runs/:id/cancel"
        );
    }

    #[tokio::test]
    async fn git_worktree_checks_out_pr_commit_feeds_downstream_steps_and_cleans_up() {
        let tmp = std::env::temp_dir().join(format!(
            "eliv-server-wt-e2e-{}",
            ulid::Ulid::new().to_string().to_lowercase()
        ));
        let remote_bare = tmp.join("remote.git");
        let author = tmp.join("author");
        let clone_dir = tmp.join("clone");
        let data_dir = tmp.join("data");
        std::fs::create_dir_all(&remote_bare).unwrap();
        std::fs::create_dir_all(&author).unwrap();
        std::fs::create_dir_all(&data_dir).unwrap();

        let git_ok = |dir: &std::path::Path, args: &[&str]| -> String {
            let out = std::process::Command::new("git")
                .current_dir(dir)
                .args(args)
                .env("GIT_TERMINAL_PROMPT", "0")
                .output()
                .expect("spawn git");
            assert!(
                out.status.success(),
                "git {:?} failed: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).into_owned()
        };

        git_ok(&remote_bare, &["init", "--bare"]);
        git_ok(&author, &["init"]);
        git_ok(&author, &["config", "user.name", "Test"]);
        git_ok(&author, &["config", "user.email", "test@example.com"]);
        std::fs::write(author.join("base.txt"), "main-only\n").unwrap();
        git_ok(&author, &["add", "."]);
        git_ok(&author, &["commit", "-m", "base"]);
        let base_branch = git_ok(&author, &["rev-parse", "--abbrev-ref", "HEAD"])
            .trim()
            .to_string();
        let remote_str = remote_bare.to_string_lossy().into_owned();
        git_ok(&author, &["remote", "add", "origin", &remote_str]);
        git_ok(&author, &["push", "origin", &base_branch]);

        // Clone project BEFORE PR commit exists
        git_ok(&tmp, &["clone", &remote_str, &clone_dir.to_string_lossy()]);

        // Push PR #99 head commit to bare remote
        git_ok(&author, &["checkout", "-b", "feat/pr99"]);
        std::fs::write(author.join("pr99_marker.txt"), "pr-99-verified").unwrap();
        git_ok(&author, &["add", "."]);
        git_ok(&author, &["commit", "-m", "pr 99"]);
        let pr99_sha = git_ok(&author, &["rev-parse", "HEAD"]).trim().to_string();
        git_ok(&author, &["push", "origin", "HEAD:refs/pull/99/head"]);

        let db = Db::open_in_memory().unwrap();
        let proj = db
            .upsert_project("demo-wt", "Demo WT", &clone_dir.to_string_lossy(), None)
            .unwrap();
        let state = Arc::new(
            AppState::new(
                ElivConfig::default(),
                PathBuf::from("config.toml"),
                data_dir.clone(),
                None,
                db,
                PtyManager::new(1024),
                "http://127.0.0.1:7420".to_string(),
            )
            .with_memory_secrets(),
        );
        let token = state.ui_token.clone();
        let app = router(Arc::clone(&state), None);

        let read_cmd = if cfg!(windows) {
            "type pr99_marker.txt"
        } else {
            "cat pr99_marker.txt"
        };
        let graph = json!({
            "schema_version": 1,
            "id": "g-wt-e2e",
            "name": "PR Scratch Worktree",
            "nodes": [
                { "id": "trig", "kind": "trigger.action", "label": "Start", "config": {} },
                {
                    "id": "wt",
                    "kind": "git.worktree",
                    "label": "Checkout PR",
                    "config": {
                        "pr_number": 99,
                        "fetch_if_missing": true,
                        "keep_on_failure": false
                    }
                },
                {
                    "id": "cmd",
                    "kind": "action.command",
                    "label": "Read PR Marker",
                    "config": {
                        "command": read_cmd,
                        "read_only": true,
                        "require_approval": false
                    }
                },
                {
                    "id": "gate",
                    "kind": "gate.approval",
                    "label": "Confirm Cleanup",
                    "config": { "title": "Proceed?", "payload": { "marker": "{{cmd.stdout}}" } }
                },
                {
                    "id": "notify",
                    "kind": "notify.eliv",
                    "label": "Done",
                    "config": { "title": "Finished", "message": "{{cmd.stdout}}" }
                }
            ],
            "edges": [
                { "id": "e1", "kind": "flow", "from": "trig", "from_port": "out", "to": "wt", "to_port": "in" },
                { "id": "e2", "kind": "flow", "from": "wt", "from_port": "out", "to": "cmd", "to_port": "in" },
                { "id": "e3", "kind": "data", "from": "wt", "from_port": "path", "to": "cmd", "to_port": "cwd" },
                { "id": "e4", "kind": "flow", "from": "cmd", "from_port": "pass", "to": "gate", "to_port": "in" },
                { "id": "e5", "kind": "flow", "from": "gate", "from_port": "approved", "to": "notify", "to_port": "in" }
            ]
        });

        state
            .db
            .create_workflow_template(eliv_core::workflows::NewWorkflowTemplate {
                id: "tpl-wt-e2e".into(),
                slug: "wt-e2e".into(),
                name: "PR Scratch Worktree".into(),
                description: String::new(),
                graph_json: graph.to_string(),
                schema_version: 1,
                builtin: false,
            })
            .unwrap();

        // 1. Run executes git.worktree + action.command inside detached PR checkout, pauses at gate
        let run_resp = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                "/api/workflows/runs",
                Some(&token),
                Some(json!({
                    "template_id": "tpl-wt-e2e",
                    "project_id": proj.id,
                    "wait": true
                })),
            ))
            .await
            .unwrap();
        assert_eq!(run_resp.status(), StatusCode::CREATED);
        let run_rec: WorkflowRunRecord = serde_json::from_slice(
            &axum::body::to_bytes(run_resp.into_body(), 64 * 1024)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(run_rec.status, WorkflowRunStatus::WaitingApproval);

        let steps = state.db.list_workflow_run_steps(&run_rec.id).unwrap();
        let wt_step = steps.iter().find(|s| s.node_id == "wt").unwrap();
        let wt_out = wt_step.output.as_ref().unwrap();
        let wt_path_str = wt_out["path"].as_str().unwrap().to_string();
        assert_eq!(wt_out["commit"], pr99_sha);
        assert!(
            std::path::Path::new(&wt_path_str).is_dir(),
            "scratch worktree must remain alive while paused in WaitingApproval"
        );

        let cmd_step = steps.iter().find(|s| s.node_id == "cmd").unwrap();
        assert!(
            cmd_step.output.as_ref().unwrap()["stdout"]
                .as_str()
                .unwrap()
                .contains("pr-99-verified")
        );
        // Source clone remains completely clean!
        assert!(!clone_dir.join("pr99_marker.txt").exists());
        assert!(git_ok(&clone_dir, &["status", "--porcelain"]).trim().is_empty());

        // 2. Approve gate -> run completes Succeeded -> scratch worktree automatically cleaned up!
        let approvals = state
            .db
            .list_workflow_approvals(Some(WorkflowApprovalStatus::Pending))
            .unwrap();
        let appr = approvals.iter().find(|a| a.run_id == run_rec.id).unwrap();
        let approve_resp = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                &format!("/api/workflows/approvals/{}/decide", appr.id),
                Some(&token),
                Some(json!({ "status": "approved", "wait": true })),
            ))
            .await
            .unwrap();
        assert_eq!(approve_resp.status(), StatusCode::OK);

        let final_run = state.db.get_workflow_run(&run_rec.id).unwrap().unwrap();
        assert_eq!(final_run.status, WorkflowRunStatus::Succeeded);
        assert!(
            !std::path::Path::new(&wt_path_str).exists(),
            "scratch worktree must be automatically removed once run succeeds"
        );
        let wt_list = git_ok(&clone_dir, &["worktree", "list"]);
        assert!(!wt_list.contains(&wt_path_str));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
