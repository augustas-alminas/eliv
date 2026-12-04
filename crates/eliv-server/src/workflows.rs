//! Workflow catalog (`GET /api/workflows/catalog`), API backend CRUD (`/api/api-backends/*`),
//! template/tool/binding CRUD, read-only run inspection, and UI-token-gated approval decisions.

use crate::routes::ApiError;
use crate::state::AppState;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use eliv_core::config::slugify_id;
use eliv_core::types::HarnessKind;
use eliv_core::workflows::{
    ApiBackendKind, ApiBackendPatch, ApiBackendRecord, DecideWorkflowApproval, ModelPricing,
    NewApiBackend, NewProjectWorkflow, NewWorkflowTemplate, NewWorkflowTool, ProjectWorkflowPatch,
    ProjectWorkflowRecord, WorkflowApprovalRecord, WorkflowApprovalStatus, WorkflowRunListQuery,
    WorkflowRunRecord, WorkflowRunStatus, WorkflowRunStepRecord, WorkflowTemplatePatch,
    WorkflowTemplateRecord, WorkflowToolKind, WorkflowToolPatch, WorkflowToolRecord,
};
use eliv_workflow::{
    EnumOption, NodeRegistry, TYPE_ELIV_HARNESS, TYPE_ELIV_MODEL, TYPE_ELIV_PROFILE,
    TYPE_ELIV_PROJECT, TypeRegistry, ValidationIssue, WorkflowCatalogSnapshot, WorkflowGraph,
    validate_graph,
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
}

fn default_max_concurrent() -> i64 {
    2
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
}

pub(crate) async fn decide_workflow_approval(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<DecideApprovalReq>,
) -> Result<Json<WorkflowApprovalRecord>, ApiError> {
    state
        .db
        .decide_workflow_approval(
            &id,
            DecideWorkflowApproval {
                status: req.status,
                edited_payload: req.edited_payload,
            },
        )
        .map_err(map_core_err)?
        .map(Json)
        .ok_or_else(|| ApiError::not_found(format!("Workflow approval '{id}' not found")))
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
                    "name": "spark",
                    "kind": "openai_compatible",
                    "base_url": "http://spark.local:8000",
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
                "/api/secrets/spark_key",
                Some(&token),
                Some(json!({ "value": "secret-spark-value-9999" })),
            ))
            .await
            .unwrap();
        assert_eq!(put_secret.status(), StatusCode::OK);
        let secret_bytes = axum::body::to_bytes(put_secret.into_body(), 16 * 1024)
            .await
            .unwrap();
        let secret_text = String::from_utf8_lossy(&secret_bytes);
        assert!(secret_text.contains("spark_key"));
        assert!(!secret_text.contains("secret-spark-value-9999"));

        let post_backend = app
            .clone()
            .oneshot(req_builder(
                Method::POST,
                "/api/api-backends",
                Some(&token),
                Some(json!({
                    "name": "spark-local",
                    "kind": "openai_compatible",
                    "base_url": "http://spark.local:8000",
                    "secret_ref": "{{secret.spark_key}}",
                    "default_model": "qwen3-coder-32b",
                    "models": ["qwen3-coder-32b", "qwen2.5-vl-72b"]
                })),
            ))
            .await
            .unwrap();
        assert_eq!(post_backend.status(), StatusCode::CREATED);

        // 3. Live catalog dynamically populates `eliv.model` from configured backends without requiring UI token.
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
}
