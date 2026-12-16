use crate::delegation::{
    CreateDelegationReq, DelegationError, InboxPollResp, SendMessageReq, SendMessageResp,
};
use crate::embedded_ui;
use crate::preview;
use crate::pulls::PrRefresh;
use crate::state::AppState;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::middleware;
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use eliv_core::config::{expand_tilde, normalize_path, slugify_id};
use eliv_core::db::NewSession;
use eliv_core::git::GitSnapshot;
use eliv_core::types::{
    BootstrapResponse, HarnessKind, HealthResponse, ImportBatchResult, ImportableSession,
    ImportableSessionsResponse, ProjectHooksView, ProjectProviderStatus, ServerEvent, SessionKind,
    SessionStatus, SessionView, TitleSource, UiPublic,
};
use eliv_providers::{ImportDiscoveryQuery, SessionContext};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;
use tower_http::services::ServeDir;
use tracing::debug;

pub fn router(state: Arc<AppState>, ui_dir: Option<PathBuf>) -> Router {
    let own_hosts = Arc::new(own_hosts(&state.eliv_url));
    let api = Router::new()
        .route("/api/health", get(health))
        .route("/api/internal/shutdown", post(internal_shutdown))
        .route("/api/bootstrap", get(bootstrap))
        .route(
            "/api/preferences",
            get(crate::preferences::get_preferences).patch(crate::preferences::patch_preferences),
        )
        .route(
            "/api/ui-state",
            get(crate::preferences::get_ui_state).patch(crate::preferences::patch_ui_state),
        )
        .route(
            "/api/profiles",
            get(crate::profiles::list_profiles).post(crate::profiles::create_profile),
        )
        .route(
            "/api/profiles/presets",
            get(crate::profiles::list_profile_presets),
        )
        .route(
            "/api/profiles/check-binary",
            get(crate::profiles::check_binary),
        )
        .route(
            "/api/profiles/versions/refresh",
            post(crate::profile_versions::refresh_profile_versions),
        )
        .route(
            "/api/profiles/{name}",
            get(crate::profiles::get_profile)
                .patch(crate::profiles::update_profile)
                .delete(crate::profiles::delete_profile),
        )
        .route(
            "/api/profiles/{name}/update",
            post(crate::profile_versions::start_profile_update),
        )
        .route(
            "/api/profile-updates",
            get(crate::profile_versions::list_profile_updates),
        )
        .route(
            "/api/profile-updates/{run_id}/cancel",
            post(crate::profile_versions::cancel_profile_update),
        )
        .route(
            "/api/profile-updates/{run_id}",
            delete(crate::profile_versions::dismiss_profile_update),
        )
        .route("/api/hooks/{harness}", post(ingest_hook))
        .route("/api/fs/browse", get(browse_fs))
        .route("/api/fs/pick-folder", post(pick_folder))
        .route("/api/projects", get(list_projects).post(create_project))
        .route(
            "/api/projects/{id}",
            delete(delete_project).patch(crate::projects::update_project),
        )
        .route("/api/projects/{id}/settings", get(crate::projects::get_project_settings))
        .route(
            "/api/projects/{id}/actions/{action_id}/run",
            post(crate::companions::run_project_action),
        )
        .route("/api/projects/{id}/importable", get(list_importable_sessions))
        .route("/api/projects/{id}/tree", get(preview::get_project_tree))
        .route("/api/projects/{id}/hooks", get(get_project_hooks))
        .route(
            "/api/projects/{id}/hooks/{harness}",
            post(install_project_hook).delete(uninstall_project_hook),
        )
        .route("/api/sessions", get(list_sessions).post(create_session))
        .route("/api/sessions/import", post(import_session))
        .route("/api/sessions/import-batch", post(import_sessions_batch))
        .route(
            "/api/sessions/{id}",
            patch(update_session).delete(delete_session),
        )
        .route("/api/sessions/{id}/resume", post(resume_session))
        .route("/api/sessions/{id}/kill", post(kill_session))
        .route(
            "/api/sessions/{id}/ui-state",
            patch(crate::preferences::patch_session_ui_state),
        )
        .route(
            "/api/sessions/{id}/ack-done",
            post(crate::preferences::ack_session_done),
        )
        .route(
            "/api/sessions/{id}/dismiss-cache-warning",
            post(crate::preferences::dismiss_cache_warning),
        )
        .route("/api/sessions/{id}/prs/refresh", post(refresh_session_prs))
        .route("/api/prs/refresh", post(refresh_prs))
        .route(
            "/api/sessions/{id}/files",
            get(list_session_files).delete(clear_session_files),
        )
        .route(
            "/api/sessions/{id}/files/{file_id}",
            delete(delete_session_file),
        )
        .route(
            "/api/sessions/{id}/repos",
            get(list_session_repos).post(add_session_repo),
        )
        .route("/api/sessions/{id}/changes", get(get_session_changes))
        .route("/api/sessions/{id}/diff", get(get_session_diff))
        .route("/api/sessions/{id}/transcript", get(get_session_transcript))
        .route("/api/sessions/{id}/usage", get(crate::usage::get_session_usage))
        .route("/api/search", get(search_transcripts))
        .route("/api/usage/summary", get(crate::usage::get_usage_summary))
        .route(
            "/api/usage/config",
            get(crate::usage::get_usage_config).patch(crate::usage::patch_usage_config),
        )
        .route("/api/usage/refresh", post(crate::usage::refresh_usage))
        .route("/api/usage/pricing-catalog", get(crate::usage::get_pricing_catalog))
        .route(
            "/api/sessions/{id}/terminals",
            get(crate::companions::list_session_terminals)
                .post(crate::companions::create_session_terminal),
        )
        .route(
            "/api/sessions/{id}/terminals/{pty_id}",
            delete(crate::companions::delete_session_terminal),
        )
        .route("/api/sessions/{id}/inbox", get(poll_session_inbox))
        .route("/api/sessions/{id}/launch-prompt", post(crate::drafts::take_launch_prompt))
        .route(
            "/api/drafts",
            get(crate::drafts::list_drafts).post(crate::drafts::create_draft),
        )
        .route(
            "/api/drafts/{id}",
            patch(crate::drafts::update_draft).delete(crate::drafts::delete_draft),
        )
        // The upload streams its body with its own 50 MiB cap: axum's 2 MB default applies to buffered extractors,
        // not to `Body`.
        .route(
            "/api/drafts/{id}/attachments",
            post(crate::attachments::upload_attachment),
        )
        .route(
            "/api/drafts/{id}/attachments/from-paths",
            post(crate::attachments::attach_from_paths),
        )
        .route(
            "/api/drafts/{id}/attachments/{attachment_id}",
            delete(crate::attachments::delete_attachment),
        )
        .route(
            "/api/delegations",
            get(list_delegations).post(create_delegation),
        )
        .route("/api/delegations/{id}", get(get_delegation))
        .route(
            "/api/delegations/{id}/messages",
            post(send_delegation_message),
        )
        .route("/api/delegations/{id}/cancel", post(cancel_delegation))
        .route("/api/preview/open", post(preview::open_preview))
        .route("/api/preview/file", get(preview::get_preview_file))
        .route("/api/preview/open-in-editor", post(preview::open_in_editor))
        .route("/api/preview/reveal", post(preview::reveal_in_explorer))
        .route("/ws/events", get(ws_events))
        .route("/ws/pty/{id}", get(ws_pty));

    let app = if let Some(dir) = ui_dir {
        let index_path = Arc::new(dir.join("index.html"));
        let root_index = Arc::clone(&index_path);
        let fallback_index = Arc::clone(&index_path);
        let fallback_state = Arc::clone(&state);
        api.route(
            "/",
            get(move |State(st): State<Arc<AppState>>| {
                let path = Arc::clone(&root_index);
                async move { serve_disk_index(st, path).await }
            }),
        )
        .fallback_service(
            ServeDir::new(dir)
                .append_index_html_on_directories(false)
                .fallback(get(move || {
                    let st = Arc::clone(&fallback_state);
                    let path = Arc::clone(&fallback_index);
                    async move { serve_disk_index(st, path).await }
                })),
        )
        .with_state(state)
    } else {
        api.fallback(embedded_ui::fallback_handler).with_state(state)
    };

    app.layer(middleware::from_fn_with_state(own_hosts, same_origin_only))
}

async fn serve_disk_index(state: Arc<AppState>, index_path: Arc<PathBuf>) -> Response {
    match tokio::fs::read(&*index_path).await {
        Ok(bytes) => {
            let prefs = state.preferences_view();
            let rendered =
                crate::preferences::inject_html_theme_attrs(bytes, &prefs.theme, &prefs.register);
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                .header(header::CACHE_CONTROL, "no-cache")
                .body(axum::body::Body::from(rendered))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        Err(_) => (StatusCode::NOT_FOUND, "Not found").into_response(),
    }
}

/// `host:port` forms that name this daemon: loopback names at its port, and the address it was bound to.
fn own_hosts(eliv_url: &str) -> Vec<String> {
    let bound = eliv_url.trim_start_matches("http://").trim_end_matches('/').to_ascii_lowercase();
    let port = bound.rsplit_once(':').map_or("", |(_, port)| port);
    let mut hosts: Vec<String> = ["127.0.0.1", "localhost", "[::1]"]
        .iter()
        .map(|host| format!("{host}:{port}"))
        .collect();
    if !hosts.contains(&bound) {
        hosts.push(bound);
    }
    hosts
}

/// A web page the person visits, or a name rebound to 127.0.0.1, gets nothing: the daemon answers only requests
/// naming its own host, from its own origin or from no page at all (the CLI, hooks). API and WebSocket routes also
/// reject browser `Sec-Fetch-Site` values other than `same-origin` or `none` (blocking cross-site `<img>`/`<script>`
/// subresource probes where browsers omit `Origin`).
fn is_own_request(
    own: &[String],
    host: Option<&str>,
    origin: Option<&str>,
    sec_fetch_site: Option<&str>,
    is_api_or_ws: bool,
) -> bool {
    let named = |host: &str| own.iter().any(|own| own.eq_ignore_ascii_case(host));
    let fetch_site_ok = !is_api_or_ws
        || sec_fetch_site.is_none_or(|site| {
            site.eq_ignore_ascii_case("same-origin") || site.eq_ignore_ascii_case("none")
        });
    host.is_some_and(named)
        && origin.is_none_or(|origin| origin.strip_prefix("http://").is_some_and(named))
        && fetch_site_ok
}

async fn same_origin_only(
    State(own): State<Arc<Vec<String>>>,
    request: axum::extract::Request,
    next: middleware::Next,
) -> Response {
    let path = request.uri().path();
    let is_api_or_ws = path.starts_with("/api/") || path.starts_with("/ws/");
    let headers = request.headers();
    let value = |name: &str| headers.get(name).and_then(|v: &HeaderValue| v.to_str().ok());
    if !is_own_request(
        &own,
        value(header::HOST.as_str()),
        value(header::ORIGIN.as_str()),
        value("sec-fetch-site"),
        is_api_or_ws,
    ) {
        return ApiError::forbidden("Requests must come from ELIV's own origin and host").into_response();
    }
    let mut response = next.run(request).await;
    // A frame inside ELIV's pages may hold srcdoc documents only: it cannot navigate to a web page or a data: or
    // blob: URL, which would carry data out in its address or leave the preview's policy behind.
    response
        .headers_mut()
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(HeaderValue::from_static("frame-src 'none'"));
    response
}

#[derive(Debug, Serialize)]
struct ApiErrorBody {
    error: String,
}

#[derive(Debug)]
pub(crate) struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    pub(crate) fn bad_request(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: msg.into(),
        }
    }
    fn forbidden(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            message: msg.into(),
        }
    }
    pub(crate) fn conflict(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            message: msg.into(),
        }
    }
    pub(crate) fn not_found(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: msg.into(),
        }
    }
    pub(crate) fn internal(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: msg.into(),
        }
    }
    pub(crate) fn payload_too_large(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::PAYLOAD_TOO_LARGE,
            message: msg.into(),
        }
    }
    /// What the error says, for a caller that reports several outcomes in one response.
    pub(crate) fn message(&self) -> &str {
        &self.message
    }
}

impl From<DelegationError> for ApiError {
    fn from(err: DelegationError) -> Self {
        match err {
            DelegationError::BadRequest(m) => Self::bad_request(m),
            DelegationError::Forbidden(m) => Self::forbidden(m),
            DelegationError::NotFound(m) => Self::not_found(m),
            DelegationError::Conflict(m) => Self::conflict(m),
            DelegationError::Internal(m) => Self::internal(m),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(ApiErrorBody {
                error: self.message,
            }),
        )
            .into_response()
    }
}

async fn health(State(state): State<Arc<AppState>>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        uptime_ms: state.started_at.elapsed().as_millis() as u64,
        platform: std::env::consts::OS.to_string(),
    })
}

#[derive(Debug, Deserialize)]
struct InternalShutdownReq {
    token: String,
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

async fn internal_shutdown(
    State(state): State<Arc<AppState>>,
    Json(req): Json<InternalShutdownReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(expected) = state.shutdown_token.as_deref() else {
        return Err(ApiError::not_found("Shutdown endpoint is disabled"));
    };
    if !constant_time_eq(req.token.as_bytes(), expected.as_bytes()) {
        return Err(ApiError::forbidden("Invalid shutdown token"));
    }
    state.shutdown_notify.notify_one();
    Ok(Json(serde_json::json!({ "status": "shutting_down" })))
}

async fn bootstrap(
    State(state): State<Arc<AppState>>,
) -> Result<Json<BootstrapResponse>, ApiError> {
    let projects: Vec<eliv_core::ProjectRecord> = state
        .db
        .list_projects(false)
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let alive = state.pty.alive_ids();
    let delegations = state.db.list_delegation_summaries().unwrap_or_default();
    let sessions = state
        .db
        .list_sessions(None)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .into_iter()
        .map(|session| {
            let pty_alive = alive.contains(&session.id);
            let delegation = delegations.get(&session.id).cloned();
            state.view(session, pty_alive, delegation)
        })
        .collect();

    let profiles = state.public_profiles();
    let mut project_hooks: BTreeMap<String, Vec<ProjectProviderStatus>> = BTreeMap::new();
    for proj in &projects {
        project_hooks.insert(
            proj.id.clone(),
            eliv_providers::inspect_project_all(
                FsPath::new(&proj.root_path),
                &state.data_dir,
                state.eliv_exe.as_deref(),
            ),
        );
    }

    let preferences = state.preferences_view();
    let workbench_state = state.workbench_state();
    let session_ui = state
        .db
        .list_session_ui_states(eliv_core::preferences::MAX_SESSION_UI_ENTRIES)
        .unwrap_or_default();
    let codex_homes = codex_model_homes(&state.profiles_map());
    let model_catalog = tokio::task::spawn_blocking(move || {
        let mut catalog = eliv_core::preferences::default_model_catalog();
        let codex_models = eliv_providers::codex::discover_models_for_homes(&codex_homes);
        if !codex_models.is_empty() {
            catalog.builtin_models.insert("codex".to_string(), codex_models);
        }
        catalog
    })
    .await
    .unwrap_or_else(|_| eliv_core::preferences::default_model_catalog());

    Ok(Json(BootstrapResponse {
        version: env!("CARGO_PKG_VERSION").to_string(),
        config_path: state.config_path.to_string_lossy().into_owned(),
        ui: UiPublic {
            theme: preferences.theme.clone(),
            register: preferences.register.clone(),
            font_size: preferences.terminal.font_size,
            font_family: preferences.terminal.font_family.clone(),
            line_height: preferences.terminal.line_height,
            renderer: preferences.terminal.renderer.clone(),
        },
        preferences,
        workbench_state,
        session_ui,
        model_catalog,
        profiles,
        projects,
        project_hooks,
        sessions,
        drafts: state.db.list_drafts().unwrap_or_default(),
        profile_updates: state.profile_updates.list_views(),
    }))
}

fn codex_model_homes(
    profiles: &std::collections::BTreeMap<String, eliv_core::config::ProfileConfig>,
) -> Vec<PathBuf> {
    let mut homes = Vec::new();
    for profile in profiles.values() {
        if profile.harness == HarnessKind::Codex
            && let Some(dir) = eliv_providers::codex::home(Some(profile))
        {
            homes.push(dir);
        }
    }
    if let Some(default_home) = eliv_providers::codex::home(None) {
        homes.push(default_home);
    }
    homes
}

#[derive(Debug, Default, Deserialize)]
struct ListProjectsQuery {
    #[serde(default)]
    include_archived: bool,
}

async fn list_projects(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ListProjectsQuery>,
) -> Result<Json<Vec<eliv_core::ProjectRecord>>, ApiError> {
    let projects = state
        .db
        .list_projects(query.include_archived)
        .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(projects))
}

#[derive(Debug, Deserialize)]
struct BrowseFsQuery {
    path: Option<String>,
}

#[derive(Debug, Serialize)]
struct FsEntry {
    name: String,
    path: String,
    is_git: bool,
    already_added: bool,
}

#[derive(Debug, Serialize)]
struct FsRootShortcut {
    label: String,
    path: String,
}

#[derive(Debug, Serialize)]
struct BrowseFsResponse {
    current: String,
    parent: Option<String>,
    roots: Vec<FsRootShortcut>,
    entries: Vec<FsEntry>,
}

#[derive(Debug, Serialize)]
struct PickFolderResponse {
    path: Option<String>,
    name: Option<String>,
}

async fn pick_folder() -> Result<Json<PickFolderResponse>, ApiError> {
    let picked = tokio::task::spawn_blocking(|| {
        rfd::FileDialog::new()
            .set_title("Select folder")
            .pick_folder()
    })
    .await
    .map_err(|e| ApiError::internal(format!("Folder picker failed: {e}")))?;

    match picked {
        Some(dir) => {
            let normalized = normalize_path(&dir);
            let name = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|n| !n.is_empty());
            Ok(Json(PickFolderResponse {
                path: Some(normalized),
                name,
            }))
        }
        None => Ok(Json(PickFolderResponse {
            path: None,
            name: None,
        })),
    }
}

async fn browse_fs(
    State(state): State<Arc<AppState>>,
    Query(query): Query<BrowseFsQuery>,
) -> Result<Json<BrowseFsResponse>, ApiError> {
    let existing_projects = state
        .db
        .list_projects(false)
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let existing_paths: std::collections::HashSet<String> = existing_projects
        .iter()
        .map(|p| p.root_path.to_lowercase())
        .collect();

    let default_start = existing_projects
        .first()
        .and_then(|p| PathBuf::from(&p.root_path).parent().map(PathBuf::from))
        .or_else(|| std::env::current_dir().ok().and_then(|d| d.parent().map(PathBuf::from)))
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));

    let requested = query
        .path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| PathBuf::from(expand_tilde(s)))
        .filter(|p| p.is_dir())
        .unwrap_or(default_start);

    let result = tokio::task::spawn_blocking(move || {
        let current = normalize_path(&requested);
        let current_path = PathBuf::from(&current);
        let parent = current_path
            .parent()
            .map(normalize_path)
            .filter(|p| p != &current);

        let mut entries = Vec::new();
        if let Ok(read_dir) = std::fs::read_dir(&current_path) {
            for entry in read_dir.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') || name == "node_modules" || name == "target" {
                    continue;
                }
                let norm = normalize_path(&path);
                let is_git = path.join(".git").exists();
                let already_added = existing_paths.contains(&norm.to_lowercase());
                entries.push(FsEntry {
                    name,
                    path: norm,
                    is_git,
                    already_added,
                });
            }
        }
        // Git repositories first, then alphabetical.
        entries.sort_by(|a, b| {
            b.is_git
                .cmp(&a.is_git)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });

        let roots = collect_root_shortcuts(&existing_projects);
        BrowseFsResponse {
            current,
            parent,
            roots,
            entries,
        }
    })
    .await
    .map_err(|e| ApiError::internal(format!("Browse failed: {e}")))?;

    Ok(Json(result))
}

fn collect_root_shortcuts(projects: &[eliv_core::ProjectRecord]) -> Vec<FsRootShortcut> {
    let mut shortcuts = Vec::new();
    let mut seen = std::collections::HashSet::new();

    let mut push = |label: String, path: PathBuf| {
        if path.is_dir() {
            let norm = normalize_path(&path);
            if seen.insert(norm.to_lowercase()) {
                shortcuts.push(FsRootShortcut { label, path: norm });
            }
        }
    };

    // Parent folders of registered projects (e.g. C:\workspace) first.
    for proj in projects {
        if let Some(parent) = PathBuf::from(&proj.root_path).parent() {
            let label = parent
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| parent.to_string_lossy().into_owned());
            push(label, parent.to_path_buf());
        }
    }

    if let Some(home) = dirs::home_dir() {
        push("Home".to_string(), home);
    }

    #[cfg(windows)]
    {
        for letter in 'A'..='Z' {
            let drive = PathBuf::from(format!("{letter}:\\"));
            if drive.is_dir() {
                push(format!("{letter}:"), drive);
            }
        }
    }
    #[cfg(not(windows))]
    {
        push("/".to_string(), PathBuf::from("/"));
    }

    shortcuts
}

#[derive(Debug, Deserialize)]
struct CreateProjectReq {
    path: String,
    name: Option<String>,
    default_profile: Option<String>,
}

async fn create_project(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateProjectReq>,
) -> Result<(StatusCode, Json<eliv_core::ProjectRecord>), ApiError> {
    let expanded = expand_tilde(req.path.trim());
    let path = PathBuf::from(&expanded);
    if !path.is_dir() {
        return Err(ApiError::bad_request(format!(
            "Project directory does not exist: {}",
            path.display()
        )));
    }
    let root_path = normalize_path(&path);
    let name = req
        .name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "project".to_string());
    let id = slugify_id(&name);

    let project = state
        .db
        .upsert_project(&id, &name, &root_path, req.default_profile.as_deref())
        .map_err(|e| ApiError::internal(e.to_string()))?;
    state.refresh_project_layout(&project).await;
    state.prs.invalidate_open_feed();
    crate::pulls::spawn_open_pr_refresh(&state, PrRefresh::Forced);
    let providers = eliv_providers::inspect_project_all(
        FsPath::new(&project.root_path),
        &state.data_dir,
        state.eliv_exe.as_deref(),
    );
    state.broadcast(ServerEvent::ProjectUpsert {
        project: project.clone(),
    });
    state.broadcast(ServerEvent::ProjectHooksUpdated {
        project_id: project.id.clone(),
        providers,
    });
    Ok((StatusCode::CREATED, Json(project)))
}

async fn delete_project(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let archived = state
        .db
        .archive_project(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if !archived {
        return Err(ApiError::not_found(format!("Project {id} not found")));
    }
    crate::drafts::remove_project_drafts(&state, &id);
    state.broadcast(ServerEvent::ProjectRemoved { project_id: id });
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
struct ListSessionsQuery {
    project_id: Option<String>,
}

async fn list_sessions(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ListSessionsQuery>,
) -> Result<Json<Vec<SessionView>>, ApiError> {
    let alive = state.pty.alive_ids();
    let delegations = state.db.list_delegation_summaries().unwrap_or_default();
    let sessions = state
        .db
        .list_sessions(query.project_id.as_deref())
        .map_err(|e| ApiError::internal(e.to_string()))?
        .into_iter()
        .map(|session| {
            let pty_alive = alive.contains(&session.id);
            let delegation = delegations.get(&session.id).cloned();
            state.view(session, pty_alive, delegation)
        })
        .collect();
    Ok(Json(sessions))
}

#[derive(Debug, Deserialize)]
struct CreateSessionReq {
    project_id: String,
    profile: String,
    title: Option<String>,
    cwd: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    /// The first message, handed to the harness as it starts (`docs/providers.md` §1.1).
    prompt: Option<String>,
    /// The draft this session was composed in: the session takes its ID and the draft is removed.
    draft_id: Option<String>,
    cols: Option<u16>,
    rows: Option<u16>,
}

fn ensure_provider_ready_for_project(
    state: &AppState,
    project: &eliv_core::ProjectRecord,
    profile_name: &str,
    profile: &eliv_core::config::ProfileConfig,
) -> Result<(), ApiError> {
    let provider = eliv_providers::provider_for(profile.harness);
    let hook_status = provider.inspect_project_hooks(
        FsPath::new(&project.root_path),
        &state.data_dir,
        state.eliv_exe.as_deref(),
    );
    if !hook_status.ready {
        let label = profile.label.as_deref().unwrap_or(profile_name);
        let msg = if hook_status.stale {
            format!(
                "{label} hooks for {} point to an older eliv binary. Sync them in Settings → Harnesses.",
                project.name
            )
        } else {
            format!(
                "Enable {label} hooks for {} in Settings → Harnesses before launching.",
                project.name
            )
        };
        return Err(ApiError::conflict(msg));
    }
    Ok(())
}

async fn create_session(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateSessionReq>,
) -> Result<(StatusCode, Json<SessionView>), ApiError> {
    let project = state
        .db
        .get_project(&req.project_id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Project {} not found", req.project_id)))?;

    let mut profile = state
        .profile_config(&req.profile)
        .ok_or_else(|| ApiError::bad_request(format!("Unknown profile: {}", req.profile)))?;

    if let Some(m) = req.model.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        profile.model = Some(m.to_string());
    }
    if let Some(e) = req.effort.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        profile.effort = Some(e.to_string());
    }

    // Gate project-local hook providers (e.g. Antigravity) per project before launching.
    ensure_provider_ready_for_project(&state, &project, &req.profile, &profile)?;
    let provider = eliv_providers::provider_for(profile.harness);

    let cwd_path = match req.cwd.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let expanded = PathBuf::from(expand_tilde(preview::strip_leading_drive_slash(raw)));
            if expanded.is_absolute() {
                expanded
            } else {
                FsPath::new(&project.root_path).join(expanded)
            }
        }
        None => PathBuf::from(&project.root_path),
    };
    if !cwd_path.is_dir() {
        return Err(ApiError::bad_request(format!(
            "Working directory does not exist: {}",
            cwd_path.display()
        )));
    }
    let cwd = normalize_path(&cwd_path);

    let label = profile.label.clone().unwrap_or_else(|| req.profile.clone());
    let mut plan = crate::drafts::LaunchPlan::settle(
        &state,
        provider,
        &label,
        req.prompt.as_deref(),
        req.draft_id.as_deref(),
    )?;
    let session_id = plan.session_id.clone();
    let from_prompt = plan
        .prompt
        .as_deref()
        .and_then(eliv_core::titles::extract_live_prompt_title);
    let (title, title_source, title_origin) = match req
        .title
        .as_deref()
        .and_then(eliv_core::titles::clean_manual_title)
    {
        Some(custom) => (custom, TitleSource::User, eliv_core::TitleOrigin::User),
        None => match from_prompt {
            Some(seeded) => (seeded, TitleSource::Auto, eliv_core::TitleOrigin::Prompt),
            None => (
                format!("{label} session"),
                TitleSource::Auto,
                eliv_core::TitleOrigin::Default,
            ),
        },
    };

    let mut launch = state.project_launch_of(&project);
    launch
        .check_shim(&profile, &label)
        .map_err(ApiError::bad_request)?;
    launch
        .prepare_context(&profile, state.eliv_exe.as_deref()).await
        .map_err(ApiError::bad_request)?;
    let ctx = SessionContext {
        session_id: &session_id,
        project_id: &project.id,
        profile_name: &req.profile,
        cwd: FsPath::new(&cwd),
        eliv_url: &state.eliv_url,
        data_dir: &state.data_dir,
        eliv_exe: state.eliv_exe.as_deref(),
        project_args: launch.args_for(profile.harness),
        project_env: &launch.env,
        attachment_dir: plan.attachment_dir.as_deref(),
    };
    let spec = provider.build_interactive_spec(&profile, &ctx, plan.prompt.as_deref());
    plan.check_program(&spec.program, &label)?;

    let record = state
        .db
        .create_session(NewSession {
            id: &session_id,
            project_id: &project.id,
            profile_name: &req.profile,
            harness: profile.harness,
            kind: SessionKind::Interactive,
            parent_session_id: None,
            title: &title,
            title_source,
            status: SessionStatus::Idle,
            cwd: &cwd,
            native_session_id: spec.assigned_native_id.as_deref(),
            transcript_path: None,
            git: GitSnapshot::default(),
            created_at: None,
            last_activity_at: None,
        })
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let _ = state.db.set_session_title_meta(
        &session_id,
        eliv_core::SessionTitleMeta {
            origin: title_origin,
            file_len: 0,
            mtime_ms: 0,
        },
    );
    if let Some(attachments_id) = plan.attachments_id.as_deref() {
        let _ = state.db.set_session_attachments_id(&session_id, Some(attachments_id));
    }

    let cols = req.cols.unwrap_or(120);
    let rows = req.rows.unwrap_or(36);
    // Hold a pulled prompt before spawning so a fast extension pull or instant PTY exit can never race it.
    plan.prepare_spawn(&state);
    if let Err(err) = state.spawn_session_pty(
        session_id.clone(),
        profile.harness,
        &spec,
        cols,
        rows,
    ) {
        // Nothing ran: the row would only be an error entry with no terminal and no transcript. The draft, if there
        // was one, is untouched, so what was written is still there to send again.
        plan.abort_spawn(&state);
        let _ = state.db.delete_session(&session_id);
        return Err(ApiError::internal(format!("Failed to start session: {err}")));
    }
    plan.started(&state);
    crate::preferences::record_session_launch_prefs(
        &state,
        &project.id,
        &req.profile,
        req.model.as_deref(),
    );

    let view = state.session_view(record);
    state.broadcast(ServerEvent::SessionUpsert {
        session: view.clone(),
    });
    state.spawn_git_refresh(session_id, cwd);
    Ok((StatusCode::CREATED, Json(view)))
}

#[derive(Debug, Deserialize, Default)]
struct ImportableQuery {
    profile: Option<String>,
    #[serde(default)]
    all_dirs: bool,
    limit: Option<usize>,
}

async fn list_importable_sessions(
    State(state): State<Arc<AppState>>,
    Path(project_id): Path<String>,
    Query(query): Query<ImportableQuery>,
) -> Result<Json<ImportableSessionsResponse>, ApiError> {
    let project = state
        .db
        .get_project(&project_id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Project {project_id} not found")))?;

    let default_limit = if query.all_dirs { 100 } else { 500 };
    let limit = query.limit.unwrap_or(default_limit).clamp(1, 2000);
    let selected_profiles: Vec<(String, eliv_core::config::ProfileConfig)> = match query
        .profile
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        Some(name) => {
            let prof = state
                .profile_config(name)
                .ok_or_else(|| ApiError::bad_request(format!("Unknown profile: {name}")))?;
            if !eliv_providers::provider_for(prof.harness)
                .capabilities()
                .supports_import
            {
                return Ok(Json(ImportableSessionsResponse {
                    project_id: project.id,
                    project_root: project.root_path,
                    total_available: 0,
                    sessions: Vec::new(),
                }));
            }
            vec![(name.to_string(), prof)]
        }
        None => state
            .profiles_map()
            .into_iter()
            .filter(|(_, p)| {
                eliv_providers::provider_for(p.harness)
                    .capabilities()
                    .supports_import
            })
            .collect(),
    };

    let project_root = PathBuf::from(&project.root_path);
    let include_other_dirs = query.all_dirs;
    let discover_limit = if include_other_dirs {
        limit
    } else {
        limit.max(2000)
    };
    let profiles_for_task = selected_profiles.clone();
    let mut discovered: Vec<ImportableSession> = tokio::task::spawn_blocking(move || {
        let mut all = Vec::new();
        for (name, profile) in &profiles_for_task {
            let provider = eliv_providers::provider_for(profile.harness);
            let q = ImportDiscoveryQuery {
                profile_name: name,
                project_root: &project_root,
                include_other_dirs,
                limit: discover_limit,
            };
            all.extend(provider.discover_importable_sessions(profile, &q));
        }
        all
    })
    .await
    .map_err(|e| ApiError::internal(format!("Import discovery failed: {e}")))?;

    // Deduplicate against sessions already tracked in ELIV.
    let alive = state.pty.alive_ids();
    let mut existing_by_harness: BTreeMap<String, Vec<eliv_core::SessionRecord>> = BTreeMap::new();
    for (_, profile) in &selected_profiles {
        let key = profile.harness.as_str().to_string();
        if let std::collections::btree_map::Entry::Vacant(entry) = existing_by_harness.entry(key) {
            let rows = state
                .db
                .list_sessions_by_harness(profile.harness)
                .map_err(|e| ApiError::internal(e.to_string()))?;
            entry.insert(rows);
        }
    }

    for item in &mut discovered {
        if let Some(existing_rows) = existing_by_harness.get(item.harness.as_str()) {
            let matched = existing_rows
                .iter()
                .find(|s| {
                    s.native_session_id.as_deref() == Some(item.native_session_id.as_str())
                        && s.profile_name == item.profile_name
                })
                .or_else(|| {
                    existing_rows.iter().find(|s| {
                        s.native_session_id.as_deref() == Some(item.native_session_id.as_str())
                    })
                });
            if let Some(found) = matched {
                item.already_imported_session_id = Some(found.id.clone());
                item.already_imported_settled = found.status == SessionStatus::Settled;
                if alive.contains(&found.id) {
                    item.active_externally = false;
                }
            }
        }
    }

    // If two profiles share the same underlying harness storage (e.g. two profiles without separate dirs),
    // deduplicate identical (harness, native_session_id) entries preferring the first configured profile.
    let mut seen_keys = std::collections::HashSet::new();
    discovered.sort_by(|a, b| {
        b.matches_project
            .cmp(&a.matches_project)
            .then_with(|| b.updated_at.cmp(&a.updated_at))
    });
    discovered.retain(|item| {
        seen_keys.insert((
            item.harness.as_str().to_string(),
            item.native_session_id.clone(),
        ))
    });
    let total_available = discovered.len();
    discovered.truncate(limit);

    Ok(Json(ImportableSessionsResponse {
        project_id: project.id,
        project_root: project.root_path,
        total_available,
        sessions: discovered,
    }))
}

#[derive(Debug, Deserialize)]
struct ImportSessionReq {
    project_id: String,
    profile: String,
    native_session_id: String,
    title: Option<String>,
    cwd: Option<String>,
    git_branch: Option<String>,
    transcript_path: Option<String>,
    created_at: Option<i64>,
    last_activity_at: Option<i64>,
    #[serde(default)]
    settled: bool,
    #[serde(default)]
    resume: bool,
    cols: Option<u16>,
    rows: Option<u16>,
}

async fn import_session(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ImportSessionReq>,
) -> Result<(StatusCode, Json<SessionView>), ApiError> {
    let project = state
        .db
        .get_project(&req.project_id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Project {} not found", req.project_id)))?;

    let profile = state
        .profile_config(&req.profile)
        .ok_or_else(|| ApiError::bad_request(format!("Unknown profile: {}", req.profile)))?;

    let provider = eliv_providers::provider_for(profile.harness);
    if !provider.capabilities().supports_import {
        return Err(ApiError::bad_request(format!(
            "Profile {} does not support session import",
            req.profile
        )));
    }

    let native_id = req.native_session_id.trim();
    if native_id.is_empty() {
        return Err(ApiError::bad_request("native_session_id cannot be empty"));
    }

    let label = profile.label.clone().unwrap_or_else(|| req.profile.clone());
    let mut launch = state.project_launch_of(&project);
    if req.resume {
        ensure_provider_ready_for_project(&state, &project, &req.profile, &profile)?;
        launch
            .check_shim(&profile, &label)
            .map_err(ApiError::bad_request)?;
    }

    // Idempotent import: return or reopen existing ELIV session if this native ID is already tracked.
    if let Some(mut existing) = state
        .db
        .find_session_by_native(profile.harness, native_id, Some(&req.profile))
        .map_err(|e| ApiError::internal(e.to_string()))?
    {
        // The session resumes with its own project's settings, which may not be the one asked for.
        let mut launch = if existing.project_id == project.id {
            launch
        } else {
            state.project_launch(&existing.project_id)
        };
        if req.resume {
            launch
                .check_shim(&profile, &label)
                .map_err(ApiError::bad_request)?;
        }
        if existing.status == SessionStatus::Settled
            && (req.resume || !req.settled)
            && let Some(reopened) = state
                .db
                .set_session_settled(&existing.id, false)
                .map_err(|e| ApiError::internal(e.to_string()))?
        {
            existing = reopened;
        }
        if req.resume && !state.pty.is_alive(&existing.id) {
            if existing.kind != SessionKind::Delegated {
                launch
                    .prepare_context(&profile, state.eliv_exe.as_deref()).await
                    .map_err(ApiError::bad_request)?;
            }
            let attachment_dir = crate::attachments::resume_folder(&state, &existing.id, &profile.binary);
            let ctx = SessionContext {
                session_id: &existing.id,
                project_id: &existing.project_id,
                profile_name: &existing.profile_name,
                cwd: FsPath::new(&existing.cwd),
                eliv_url: &state.eliv_url,
                data_dir: &state.data_dir,
                eliv_exe: state.eliv_exe.as_deref(),
                project_args: launch.args_for(profile.harness),
                project_env: &launch.env,
                attachment_dir: attachment_dir.as_deref(),
            };
            let spec = provider.build_resume_spec(&profile, &existing, &ctx);
            state
                .spawn_session_pty(
                    existing.id.clone(),
                    profile.harness,
                    &spec,
                    req.cols.unwrap_or(120),
                    req.rows.unwrap_or(36),
                )
                .map_err(|e| ApiError::internal(format!("Failed to resume session: {e}")))?;
            if let Some(resumed) = state
                .db
                .mark_session_resumed(&existing.id)
                .map_err(|e| ApiError::internal(e.to_string()))?
            {
                existing = resumed;
            }
        }
        let view = state.session_view(existing);
        state.broadcast(ServerEvent::SessionUpsert {
            session: view.clone(),
        });
        return Ok((StatusCode::OK, Json(view)));
    }

    let cwd = req
        .cwd
        .as_deref()
        .map(expand_tilde)
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .map(|p| normalize_path(&p))
        .unwrap_or_else(|| project.root_path.clone());

    let transcript_path = req
        .transcript_path
        .as_deref()
        .map(expand_tilde)
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .map(|p| normalize_path(&p));

    let title = req
        .title
        .as_deref()
        .and_then(eliv_core::titles::clean_native_title)
        .unwrap_or_else(|| {
            format!(
                "{} session",
                profile.label.as_deref().unwrap_or(&req.profile)
            )
        });

    let initial_status = if req.settled && !req.resume {
        SessionStatus::Settled
    } else {
        SessionStatus::Idle
    };

    if req.resume {
        launch
            .prepare_context(&profile, state.eliv_exe.as_deref()).await
            .map_err(ApiError::bad_request)?;
    }
    let session_id = ulid::Ulid::new().to_string();
    let record = state
        .db
        .create_session(NewSession {
            id: &session_id,
            project_id: &project.id,
            profile_name: &req.profile,
            harness: profile.harness,
            kind: SessionKind::Interactive,
            parent_session_id: None,
            title: &title,
            title_source: TitleSource::Auto,
            status: initial_status,
            cwd: &cwd,
            native_session_id: Some(native_id),
            transcript_path: transcript_path.as_deref(),
            git: GitSnapshot {
                branch: req
                    .git_branch
                    .map(|b| b.trim().to_string())
                    .filter(|b| !b.is_empty()),
                ..GitSnapshot::default()
            },
            created_at: req.created_at,
            last_activity_at: req.last_activity_at,
        })
        .map_err(|e| ApiError::internal(e.to_string()))?;

    if req.resume {
        let ctx = SessionContext {
            session_id: &record.id,
            project_id: &record.project_id,
            profile_name: &record.profile_name,
            cwd: FsPath::new(&record.cwd),
            eliv_url: &state.eliv_url,
            data_dir: &state.data_dir,
            eliv_exe: state.eliv_exe.as_deref(),
            project_args: launch.args_for(profile.harness),
            project_env: &launch.env,
            attachment_dir: None,
        };
        let spec = provider.build_resume_spec(&profile, &record, &ctx);
        if let Err(err) = state.spawn_session_pty(
            record.id.clone(),
            profile.harness,
            &spec,
            req.cols.unwrap_or(120),
            req.rows.unwrap_or(36),
        ) {
            let _ = state.db.update_session_status(
                &record.id,
                SessionStatus::Error,
                None,
                Some(&err.to_string()),
                false,
            );
            return Err(ApiError::internal(format!("Failed to resume session: {err}")));
        }
    }

    let view = state.session_view(record);
    state.broadcast(ServerEvent::SessionUpsert {
        session: view.clone(),
    });
    if initial_status != SessionStatus::Settled {
        state.spawn_git_refresh(session_id, cwd);
    }
    crate::pulls::spawn_reindex_and_match(&state);
    crate::compaction::spawn_sweep(&state);
    state.search.request_sweep();
    state.usage.request_sweep();
    Ok((StatusCode::CREATED, Json(view)))
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
struct ImportBatchItemReq {
    profile: String,
    native_session_id: String,
    title: Option<String>,
    cwd: Option<String>,
    git_branch: Option<String>,
    transcript_path: Option<String>,
    created_at: Option<i64>,
    last_activity_at: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct ImportBatchReq {
    project_id: String,
    #[serde(default = "default_true")]
    settled: bool,
    items: Vec<ImportBatchItemReq>,
}

async fn import_sessions_batch(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ImportBatchReq>,
) -> Result<Json<ImportBatchResult>, ApiError> {
    let project = state
        .db
        .get_project(&req.project_id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Project {} not found", req.project_id)))?;

    if req.items.is_empty() {
        return Ok(Json(ImportBatchResult {
            imported: Vec::new(),
            created_count: 0,
            existing_count: 0,
            skipped_count: 0,
        }));
    }
    if req.items.len() > 2000 {
        return Err(ApiError::bad_request("Batch import is limited to 2000 sessions per request"));
    }

    // Preload existing sessions per harness once for O(1) deduplication.
    let profiles_map = state.profiles_map();
    let mut existing_map: std::collections::HashMap<(String, String), eliv_core::SessionRecord> =
        std::collections::HashMap::new();
    let mut loaded_harnesses = std::collections::HashSet::new();
    for item in &req.items {
        if let Some(profile) = profiles_map.get(&item.profile) {
            let h_key = profile.harness.as_str().to_string();
            if loaded_harnesses.insert(h_key.clone()) {
                for s in state
                    .db
                    .list_sessions_by_harness(profile.harness)
                    .map_err(|e| ApiError::internal(e.to_string()))?
                {
                    if let Some(nid) = s.native_session_id.clone() {
                        existing_map.entry((h_key.clone(), nid)).or_insert(s);
                    }
                }
            }
        }
    }

    let mut imported = Vec::with_capacity(req.items.len());
    let mut created_count = 0usize;
    let mut existing_count = 0usize;
    let mut skipped_count = 0usize;
    let mut git_refresh_target: Option<(String, String)> = None;

    for item in req.items {
        let Some(profile) = profiles_map.get(&item.profile).cloned() else {
            skipped_count += 1;
            continue;
        };
        if !eliv_providers::provider_for(profile.harness)
            .capabilities()
            .supports_import
        {
            skipped_count += 1;
            continue;
        }
        let native_id = item.native_session_id.trim().to_string();
        if native_id.is_empty() {
            skipped_count += 1;
            continue;
        }

        let key = (profile.harness.as_str().to_string(), native_id.clone());
        if let Some(mut existing) = existing_map.get(&key).cloned() {
            // Reopen only if caller explicitly asked for idle; never re-settle an active session.
            if !req.settled
                && existing.status == SessionStatus::Settled
                && let Some(reopened) = state
                    .db
                    .set_session_settled(&existing.id, false)
                    .map_err(|e| ApiError::internal(e.to_string()))?
            {
                existing = reopened;
                existing_map.insert(key, existing.clone());
            }
            existing_count += 1;
            imported.push(state.session_view(existing));
            continue;
        }

        let cwd = item
            .cwd
            .as_deref()
            .map(expand_tilde)
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .map(|p| normalize_path(&p))
            .unwrap_or_else(|| project.root_path.clone());

        let transcript_path = item
            .transcript_path
            .as_deref()
            .map(expand_tilde)
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            .map(|p| normalize_path(&p));

        let title = item
            .title
            .as_deref()
            .and_then(eliv_core::titles::clean_native_title)
            .unwrap_or_else(|| {
                format!(
                    "{} session",
                    profile.label.as_deref().unwrap_or(&item.profile)
                )
            });

        let initial_status = if req.settled {
            SessionStatus::Settled
        } else {
            SessionStatus::Idle
        };

        let session_id = ulid::Ulid::new().to_string();
        let record = state
            .db
            .create_session(NewSession {
                id: &session_id,
                project_id: &project.id,
                profile_name: &item.profile,
                harness: profile.harness,
                kind: SessionKind::Interactive,
                parent_session_id: None,
                title: &title,
                title_source: TitleSource::Auto,
                status: initial_status,
                cwd: &cwd,
                native_session_id: Some(&native_id),
                transcript_path: transcript_path.as_deref(),
                git: GitSnapshot {
                    branch: item
                        .git_branch
                        .map(|b| b.trim().to_string())
                        .filter(|b| !b.is_empty()),
                    ..GitSnapshot::default()
                },
                created_at: item.created_at,
                last_activity_at: item.last_activity_at,
            })
            .map_err(|e| ApiError::internal(e.to_string()))?;

        if !req.settled && git_refresh_target.is_none() {
            git_refresh_target = Some((session_id, cwd));
        }

        existing_map.insert(key, record.clone());
        created_count += 1;
        imported.push(state.session_view(record));
    }

    if imported.len() <= 20 {
        for view in &imported {
            state.broadcast(ServerEvent::SessionUpsert {
                session: view.clone(),
            });
        }
    } else {
        state.broadcast(ServerEvent::SessionsRefresh);
    }

    if let Some((sid, cwd)) = git_refresh_target {
        state.spawn_git_refresh(sid, cwd);
    }
    if created_count > 0 {
        crate::pulls::spawn_reindex_and_match(&state);
        crate::compaction::spawn_sweep(&state);
        state.search.request_sweep();
        state.usage.request_sweep();
    }

    Ok(Json(ImportBatchResult {
        imported,
        created_count,
        existing_count,
        skipped_count,
    }))
}

#[derive(Debug, Deserialize)]
struct UpdateSessionReq {
    title: Option<String>,
    /// Optional title origin override: `"user"` (default, pins as user-renamed) or `"agent"`
    /// (used by `eliv title`; refuses to overwrite a `User`-locked title with `409 Conflict`).
    #[serde(default)]
    title_source: Option<String>,
    settled: Option<bool>,
    #[serde(default)]
    cascade_children: bool,
}

async fn update_session(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<UpdateSessionReq>,
) -> Result<Json<SessionView>, ApiError> {
    let mut record = state
        .db
        .get_session(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Session {id} not found")))?;

    if let Some(title) = req
        .title
        .as_deref()
        .and_then(eliv_core::titles::clean_manual_title)
    {
        let (origin, force) = match req.title_source.as_deref().map(str::trim) {
            None | Some("") | Some("user") => (eliv_core::TitleOrigin::User, true),
            Some("agent") => (eliv_core::TitleOrigin::Agent, false),
            Some(other) => {
                return Err(ApiError::bad_request(format!(
                    "Invalid title_source '{other}' (expected 'user' or 'agent')"
                )));
            }
        };
        match state
            .db
            .apply_session_title(&id, &title, origin, None, force)
            .map_err(|e| ApiError::internal(e.to_string()))?
        {
            eliv_core::TitleApplyResult::Updated(updated)
            | eliv_core::TitleApplyResult::Unchanged(updated) => record = updated,
            eliv_core::TitleApplyResult::LockedByUser(_) => {
                return Err(ApiError::conflict(
                    "Session title was manually set by the user; pass --force to override",
                ));
            }
            eliv_core::TitleApplyResult::NotFound => {
                return Err(ApiError::not_found(format!("Session {id} not found")));
            }
        }
    }

    if let Some(settled) = req.settled {
        if settled {
            if record.kind == SessionKind::Delegated {
                state.delegations.cancel_if_active_sync(&state, &id);
            }
            if req.cascade_children {
                state.delegations.cascade_parent_settle(&state, &id).await;
            }
            state.clear_session_subagents(&id);
            state.clear_session_spawned_version(&id);
            state.set_unread_done(&id, false);
            state.kill_session_companions(&id);
            state.pty.kill(&id);
        }
        if let Some(updated) = state
            .db
            .set_session_settled(&id, settled)
            .map_err(|e| ApiError::internal(e.to_string()))?
        {
            record = updated;
        }
        if settled {
            crate::attachments::release_session_folder(&state, &id);
        } else {
            reopen_settled_descendants(&state, &id);
        }
    }

    let view = state.session_view(record);
    state.broadcast(ServerEvent::SessionUpsert {
        session: view.clone(),
    });
    Ok(Json(view))
}

/// Settled is a whole-task state: reopening a parent reopens its settled delegated children so
/// a resumed parent can `eliv runs send` to them again (their run state is left untouched).
fn reopen_settled_descendants(state: &Arc<AppState>, id: &str) {
    let Ok(descendants) = state.db.list_descendant_session_ids(id) else {
        return;
    };
    for sid in descendants {
        let is_settled = state
            .db
            .get_session(&sid)
            .ok()
            .flatten()
            .is_some_and(|s| s.status == SessionStatus::Settled);
        if is_settled && let Ok(Some(child)) = state.db.set_session_settled(&sid, false) {
            state.broadcast(ServerEvent::SessionUpsert {
                session: state.session_view(child),
            });
        }
    }
}

#[derive(Debug, Deserialize, Default)]
struct ResumeSessionReq {
    cols: Option<u16>,
    rows: Option<u16>,
}

async fn resume_session(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    body: Option<Json<ResumeSessionReq>>,
) -> Result<Json<SessionView>, ApiError> {
    let req = body.map(|Json(v)| v).unwrap_or_default();
    let session = state
        .db
        .get_session(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Session {id} not found")))?;

    if state.pty.is_alive(&id) {
        return Ok(Json(state.session_view(session)));
    }

    let profile = state
        .profile_config(&session.profile_name)
        .ok_or_else(|| {
            ApiError::bad_request(format!(
                "Profile '{}' is no longer configured",
                session.profile_name
            ))
        })?;

    let mut launch = crate::state::ProjectLaunch::default();
    if let Some(project) = state
        .db
        .get_project(&session.project_id)
        .map_err(|e| ApiError::internal(e.to_string()))?
    {
        ensure_provider_ready_for_project(&state, &project, &session.profile_name, &profile)?;
        launch = state.project_launch_of(&project);
    }
    let label = profile.label.as_deref().unwrap_or(&session.profile_name);
    launch
        .check_shim(&profile, label)
        .map_err(ApiError::bad_request)?;

    if session.kind != SessionKind::Delegated {
        launch
            .prepare_context(&profile, state.eliv_exe.as_deref()).await
            .map_err(ApiError::bad_request)?;
    }
    let attachment_dir = crate::attachments::resume_folder(&state, &session.id, &profile.binary);
    let ctx = SessionContext {
        session_id: &session.id,
        project_id: &session.project_id,
        profile_name: &session.profile_name,
        cwd: FsPath::new(&session.cwd),
        eliv_url: &state.eliv_url,
        data_dir: &state.data_dir,
        eliv_exe: state.eliv_exe.as_deref(),
        project_args: launch.args_for(profile.harness),
        project_env: &launch.env,
        attachment_dir: attachment_dir.as_deref(),
    };
    let provider = eliv_providers::provider_for(profile.harness);
    let spec = if session.kind == SessionKind::Delegated {
        provider.build_delegate_resume_spec(&profile, &session, &ctx, None, 1)
    } else {
        provider.build_resume_spec(&profile, &session, &ctx)
    };

    if spec.assigned_native_id != session.native_session_id {
        let _ = state
            .db
            .update_session_native(&id, spec.assigned_native_id.as_deref(), None);
    }

    let cols = req.cols.unwrap_or(120);
    let rows = req.rows.unwrap_or(36);
    state
        .spawn_session_pty(id.clone(), profile.harness, &spec, cols, rows)
        .map_err(|e| ApiError::internal(format!("Failed to resume session: {e}")))?;
    state.set_unread_done(&id, false);

    let updated = state
        .db
        .mark_session_resumed(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Session {id} not found")))?;

    let view = state.session_view(updated);
    state.broadcast(ServerEvent::SessionUpsert {
        session: view.clone(),
    });
    state.spawn_git_refresh(id, session.cwd);
    Ok(Json(view))
}

#[derive(Debug, Default, Deserialize)]
struct RefreshPrsReq {
    #[serde(default)]
    force: bool,
}

/// Starts a background refresh of open pull requests across registered projects' repos and matches them to sessions;
/// changed sessions arrive over `/ws/events` as `session.upsert` (or `sessions.refresh`).
async fn refresh_prs(
    State(state): State<Arc<AppState>>,
    body: Option<Json<RefreshPrsReq>>,
) -> Json<serde_json::Value> {
    let why = if body.is_some_and(|Json(req)| req.force) {
        PrRefresh::Forced
    } else {
        PrRefresh::Viewed
    };
    let started = crate::pulls::spawn_open_pr_refresh(&state, why);
    Json(serde_json::json!({ "started": started }))
}

/// Starts a background refresh of the session's pull requests; results arrive as a `session.upsert`.
async fn refresh_session_prs(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    body: Option<Json<RefreshPrsReq>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if state
        .db
        .get_session(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .is_none()
    {
        return Err(ApiError::not_found(format!("Session {id} not found")));
    }
    let why = if body.is_some_and(|Json(req)| req.force) {
        PrRefresh::Forced
    } else {
        PrRefresh::Viewed
    };
    let started = crate::pulls::spawn_pr_refresh(&state, id, why);
    Ok(Json(serde_json::json!({ "started": started })))
}

async fn kill_session(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<SessionView>, ApiError> {
    let existing = state
        .db
        .get_session(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Session {id} not found")))?;

    if existing.kind == SessionKind::Delegated {
        state.delegations.cancel_if_active_sync(&state, &id);
    }
    state.clear_session_subagents(&id);
    state.clear_session_spawned_version(&id);
    state.set_unread_done(&id, false);
    state.kill_session_companions(&id);
    state.pty.kill(&id);
    let updated = state
        .db
        .update_session_status(&id, SessionStatus::Idle, None, None, false)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .unwrap_or(existing);

    let view = state.session_view(updated);
    state.broadcast(ServerEvent::SessionUpsert {
        session: view.clone(),
    });
    Ok(Json(view))
}

async fn delete_session(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    // Delegated children belong to their parent's task: deleting the parent deletes them too.
    let mut tree = state
        .db
        .list_descendant_session_ids(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?;
    tree.push(id.clone());
    let attachment_folders: Vec<String> = tree
        .iter()
        .filter_map(|sid| state.db.session_attachments_id(sid).ok().flatten())
        .collect();
    for sid in &tree {
        state.delegations.cancel_if_active_sync(&state, sid);
        state.clear_session_subagents(sid);
        state.clear_session_spawned_version(sid);
        state.clear_session_attention_cache(sid);
        state.clear_session_git_caches(sid);
        state.kill_session_companions(sid);
        state.pty.kill(sid);
    }
    let deleted = state
        .db
        .delete_session(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if deleted.is_empty() {
        return Err(ApiError::not_found(format!("Session {id} not found")));
    }
    for attachments_id in &attachment_folders {
        crate::attachments::release_folder(&state, attachments_id);
    }
    state.search.forget(deleted.clone());
    crate::titles::forget_sessions(&state, &deleted);
    for sid in deleted {
        state.delegations.forget_run(&sid);
        state.broadcast(ServerEvent::SessionRemoved { session_id: sid });
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn list_session_files(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<Vec<eliv_core::SessionFileRecord>>, ApiError> {
    if let Ok(Some(session)) = state.db.get_session(&id) {
        backfill_session_activity_from_transcript(&state, &session).await;
    }
    let files = state
        .db
        .list_session_files(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(files))
}

async fn delete_session_file(
    State(state): State<Arc<AppState>>,
    Path((id, file_id)): Path<(String, i64)>,
) -> Result<StatusCode, ApiError> {
    let removed = state
        .db
        .delete_session_file(&id, file_id)
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if !removed {
        return Err(ApiError::not_found(format!("File {file_id} not found")));
    }
    state.broadcast(ServerEvent::SessionFileRemoved {
        session_id: id,
        file_id,
    });
    Ok(StatusCode::NO_CONTENT)
}

async fn clear_session_files(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    state
        .db
        .clear_session_files(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?;
    state.broadcast(ServerEvent::SessionFilesCleared { session_id: id });
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
struct AddSessionRepoReq {
    path: String,
}

#[derive(Debug, Serialize)]
struct AddSessionRepoRes {
    repo_root: String,
    label: String,
}

fn is_path_within_allowed_dirs(candidate: &str, allowed: &[String]) -> bool {
    let cand_key = eliv_core::git::path_norm_key(candidate);
    allowed.iter().any(|root| {
        let root_canon = std::fs::canonicalize(root)
            .map(|p| normalize_path(&p))
            .unwrap_or_else(|_| root.clone());
        let root_key = eliv_core::git::path_norm_key(&root_canon);
        !root_key.is_empty()
            && (cand_key == root_key
                || (cand_key.starts_with(&root_key)
                    && cand_key.as_bytes().get(root_key.len()) == Some(&b'/')))
    })
}

fn collect_allowed_roots_for_session(state: &AppState, session: &eliv_core::SessionRecord) -> Vec<String> {
    let mut allowed: Vec<String> = state
        .db
        .list_projects(false)
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.root_path)
        .collect();
    allowed.push(session.cwd.clone());
    if let Ok(repos) = state.db.list_session_repos(&session.id) {
        allowed.extend(repos);
    }
    allowed
}

#[derive(Debug, Serialize)]
struct SessionRepoEntry {
    repo_root: String,
    label: String,
}

async fn list_session_repos(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<Vec<SessionRepoEntry>>, ApiError> {
    let session = state
        .db
        .get_session(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Session {id} not found")))?;
    backfill_session_activity_from_transcript(&state, &session).await;

    let project_root = state
        .db
        .get_project(&session.project_id)
        .ok()
        .flatten()
        .map(|p| p.root_path);
    let recorded = state.db.list_session_repos(&session.id).unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for repo in recorded {
        let p = FsPath::new(&repo);
        if p.is_dir() && p.join(".git").exists() && seen.insert(eliv_core::git::path_norm_key(&repo)) {
            let label = eliv_core::git::format_repo_label(&repo, project_root.as_deref());
            out.push(SessionRepoEntry {
                repo_root: repo,
                label,
            });
        }
    }
    Ok(Json(out))
}

async fn add_session_repo(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<AddSessionRepoReq>,
) -> Result<Json<AddSessionRepoRes>, ApiError> {
    let session = state
        .db
        .get_session(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Session {id} not found")))?;
    let project_root = state
        .db
        .get_project(&session.project_id)
        .ok()
        .flatten()
        .map(|p| p.root_path);

    let raw = preview::strip_leading_drive_slash(req.path.trim());
    if raw.is_empty() {
        return Err(ApiError::bad_request("Repository path cannot be empty"));
    }
    let expanded = PathBuf::from(expand_tilde(raw));
    let resolved_dir = if expanded.is_absolute() {
        expanded
    } else {
        let from_cwd = FsPath::new(&session.cwd).join(&expanded);
        if from_cwd.exists() {
            from_cwd
        } else if let Some(ref pr) = project_root {
            FsPath::new(pr).join(&expanded)
        } else {
            from_cwd
        }
    };
    let canon = std::fs::canonicalize(&resolved_dir)
        .map_err(|_| ApiError::not_found(format!("Directory not found: {raw}")))?;
    let repo_root = eliv_core::git::find_git_root_fast(&canon)
        .ok_or_else(|| ApiError::bad_request("Path is not inside a git repository"))?;

    let allowed = collect_allowed_roots_for_session(&state, &session);
    if !is_path_within_allowed_dirs(&repo_root, &allowed) {
        return Err(ApiError::forbidden("Repository is outside registered project roots"));
    }

    let (slug, branch) = eliv_core::workspace::repo_git_identity(FsPath::new(&repo_root));
    state
        .db
        .record_session_repo_with_git(&session.id, &repo_root, slug.as_deref(), branch.as_deref())
        .map_err(|e| ApiError::internal(e.to_string()))?;
    crate::pulls::spawn_reindex_and_match(&state);
    let label = eliv_core::git::format_repo_label(&repo_root, project_root.as_deref());
    Ok(Json(AddSessionRepoRes { repo_root, label }))
}

/// Lazily scans a session's transcript once per daemon lifetime to discover git repos,
/// edited file paths, and (when `session_files` is still empty) durable output artifacts.
async fn backfill_session_activity_from_transcript(
    state: &Arc<AppState>,
    session: &eliv_core::SessionRecord,
) {
    if !state.claim_transcript_activity_scan(&session.id) {
        return;
    }
    let profile = state.profile_config(&session.profile_name);
    let cache_state = Arc::clone(state);
    let sess_clone = session.clone();
    let project_root = state
        .db
        .get_project(&session.project_id)
        .ok()
        .flatten()
        .map(|p| p.root_path);

    let extracted = tokio::task::spawn_blocking(move || {
        let path = eliv_providers::resolve_transcript_path(&sess_clone, profile.as_ref())?;
        let normalized = normalize_path(&path);
        let meta = std::fs::metadata(&path).ok()?;
        let file_len = meta.len();
        let modified_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis())
            .unwrap_or(0);

        let doc = if let Some(cached) = cache_state.transcripts.get(&normalized, file_len, modified_ms) {
            cached
        } else {
            let parsed = eliv_providers::parse_transcript_file(
                sess_clone.harness,
                &sess_clone.id,
                sess_clone.native_session_id.clone(),
                &path,
            )
            .ok()?;
            cache_state
                .transcripts
                .put(normalized, file_len, modified_ms, parsed.clone());
            parsed
        };

        let mut repos: Vec<String> = Vec::new();
        let mut seen_repos = std::collections::HashSet::new();
        let mut touched_paths: Vec<String> = Vec::new();
        let mut seen_paths = std::collections::HashSet::new();
        let mut outputs: Vec<(String, String)> = Vec::new();
        let mut seen_outputs = std::collections::HashSet::new();

        for item in &doc.items {
            for block in &item.blocks {
                let eliv_core::TranscriptBlock::ToolCall { name, args, .. } = block else {
                    continue;
                };
                if !preview::is_mutating_file_tool(Some(name)) {
                    continue;
                }
                let raw_path = args
                    .get("file_path")
                    .or_else(|| args.get("path"))
                    .or_else(|| args.get("target_file"))
                    .or_else(|| args.get("TargetFile"))
                    .and_then(|v| v.as_str());
                let patch = (name == "apply_patch")
                    .then(|| args.get("input").or_else(|| args.get("patch")).and_then(|v| v.as_str()))
                    .flatten();
                for raw in raw_path.into_iter().chain(patch.into_iter().flat_map(eliv_providers::codex::patch_paths)) {
                    let resolved = resolve_session_file(&sess_clone.cwd, raw);
                    let p_key = eliv_core::git::path_norm_key(&resolved);
                    if seen_paths.insert(p_key.clone()) {
                        touched_paths.push(resolved.clone());
                    }
                    if let Some(repo) = eliv_core::git::find_git_root_fast(FsPath::new(&resolved)) {
                        let r_key = eliv_core::git::path_norm_key(&repo);
                        if seen_repos.insert(r_key) {
                            repos.push(repo);
                        }
                    }
                    if preview::is_output_artifact_hook(Some(name), &resolved)
                        && FsPath::new(&resolved).is_file()
                        && seen_outputs.insert(p_key)
                    {
                        outputs.push((resolved, name.clone()));
                    }
                }
            }
        }
        Some((repos, touched_paths, outputs))
    })
    .await
    .ok()
    .flatten();

    let Some((repos, touched_paths, outputs)) = extracted else {
        return;
    };
    for repo in repos {
        let (slug, branch) = eliv_core::workspace::repo_git_identity(FsPath::new(&repo));
        let _ = state.db.record_session_repo_with_git(
            &session.id,
            &repo,
            slug.as_deref(),
            branch.as_deref(),
        );
    }
    for path in touched_paths {
        let _ = state.db.record_session_touched_path(&session.id, &path);
    }

    // Only seed `session_files` when the session currently has none so user-cleared outputs stay cleared.
    let existing_empty = state
        .db
        .list_session_files(&session.id)
        .map(|v| v.is_empty())
        .unwrap_or(false);
    if existing_empty && !outputs.is_empty() {
        let start = outputs.len().saturating_sub(20);
        for (path, tool) in &outputs[start..] {
            let rel = project_root
                .as_deref()
                .and_then(|root| FsPath::new(path).strip_prefix(root).ok())
                .map(|p| p.to_string_lossy().replace('\\', "/"));
            let _ = state.db.upsert_session_file(
                &session.id,
                path,
                rel.as_deref(),
                eliv_core::FileSource::Hook,
                Some(tool.as_str()),
                None,
            );
        }
    }
}

#[derive(Debug, Deserialize, Default)]
struct ChangesQuery {
    mode: Option<String>,
}

#[derive(Debug, Serialize)]
struct SessionChangesResponse {
    session_id: String,
    cwd: String,
    /// `single` or `wrapper` (`docs/workspaces.md`).
    layout: &'static str,
    mode: String,
    repos: Vec<eliv_core::git::GitChangesReport>,
    total_files: usize,
    total_insertions: i64,
    total_deletions: i64,
}

async fn get_session_changes(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(query): Query<ChangesQuery>,
) -> Result<Json<SessionChangesResponse>, ApiError> {
    let session = state
        .db
        .get_session(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Session {id} not found")))?;

    backfill_session_activity_from_transcript(&state, &session).await;

    // Without an explicit query mode, honor the session's persisted choice, falling back to the layout default
    // (Branch in a wrapper, Working in a single repo; `docs/workspaces.md` §4–5).
    let effective = state.effective_changes_mode(&session.id, &session.project_id);
    let mode = match query.mode.as_deref() {
        Some(raw) => eliv_core::git::DiffMode::parse(Some(raw)),
        None => effective,
    };
    let since = state
        .take_changes_mode_refresh(&session.id, mode)
        .unwrap_or_else(std::time::Instant::now);
    let changes = crate::git_probes::session_changes(&state, &session, mode, since).await;
    let wrapper = changes.layout == eliv_core::workspace::WorkspaceLayout::Wrapper;
    let total_files = changes.repos.iter().map(|r| r.files.len()).sum();
    let total_insertions = changes.repos.iter().map(|r| r.total_insertions).sum();
    let total_deletions = changes.repos.iter().map(|r| r.total_deletions).sum();
    let mut repos = changes.repos.clone();
    // Keep the rail card's work line and counts in step with the sidebar using these exact probes, re-checking
    // effective mode after the async probe so a superseded mode cannot overwrite a newer switch.
    if mode == state.effective_changes_mode(&session.id, &session.project_id)
        && let Ok(Some(fresh_session)) = state.db.get_session(&session.id)
    {
        state.apply_session_changes(fresh_session, mode, changes);
    }
    for repo in &mut repos {
        eliv_core::git::cap_files(repo);
    }

    Ok(Json(SessionChangesResponse {
        session_id: session.id,
        cwd: session.cwd,
        layout: if wrapper { "wrapper" } else { "single" },
        mode: mode.as_str().to_string(),
        repos,
        total_files,
        total_insertions,
        total_deletions,
    }))
}

#[derive(Debug, Deserialize)]
struct DiffQuery {
    path: String,
    repo: Option<String>,
    mode: Option<String>,
    base: Option<String>,
}

async fn get_session_diff(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(query): Query<DiffQuery>,
) -> Result<Json<eliv_core::git::GitFileDiff>, ApiError> {
    let session = state
        .db
        .get_session(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Session {id} not found")))?;

    let repo_dir = if let Some(ref raw_repo) = query.repo
        && !raw_repo.trim().is_empty()
    {
        let clean = preview::strip_leading_drive_slash(raw_repo.trim());
        let canon = std::fs::canonicalize(PathBuf::from(expand_tilde(clean)))
            .map_err(|_| ApiError::not_found("Repository directory not found"))?;
        let norm = normalize_path(&canon);
        let allowed = collect_allowed_roots_for_session(&state, &session);
        if !is_path_within_allowed_dirs(&norm, &allowed) {
            return Err(ApiError::forbidden("Repository is outside registered project roots"));
        }
        canon
    } else {
        PathBuf::from(&session.cwd)
    };

    let project = state.db.get_project(&session.project_id).ok().flatten();
    let base_branches = project
        .as_ref()
        .map(|p| p.base_branches.clone())
        .unwrap_or_default();
    let mode = eliv_core::git::DiffMode::parse(query.mode.as_deref());
    let explicit_base = query.base;
    let rel_path = query.path;

    let diff = tokio::task::spawn_blocking(move || {
        eliv_core::git::probe_git_file_diff_in_repo(
            &repo_dir,
            &rel_path,
            mode,
            explicit_base.as_deref(),
            &base_branches,
        )
    })
    .await
    .map_err(|e| ApiError::internal(format!("Git diff failed: {e}")))?
    .ok_or_else(|| ApiError::bad_request("Invalid or unavailable git diff path"))?;
    Ok(Json(diff))
}

#[derive(Debug, Deserialize, Default)]
struct TranscriptQuery {
    limit: Option<usize>,
    before: Option<usize>,
    /// Read on from this item index (a window opened mid-transcript has later turns too).
    after: Option<usize>,
    /// Open the window at the item holding this transcript line (a search hit).
    around_line: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct SearchParams {
    q: String,
    limit: Option<usize>,
}

async fn search_transcripts(
    State(state): State<Arc<AppState>>,
    Query(params): Query<SearchParams>,
) -> Result<Json<crate::search::SearchResponse>, ApiError> {
    tokio::task::spawn_blocking(move || crate::search::search(&state, &params.q, params.limit))
        .await
        .map_err(|e| ApiError::internal(format!("Search task failed: {e}")))?
        .map(Json)
        .map_err(|e| ApiError::internal(format!("Search failed: {e}")))
}

async fn get_session_transcript(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(query): Query<TranscriptQuery>,
) -> Result<Json<eliv_core::TranscriptDocument>, ApiError> {
    let session = state
        .db
        .get_session(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Session {id} not found")))?;
    let profile = state.profile_config(&session.profile_name);
    let cache_state = Arc::clone(&state);
    let session_for_task = session.clone();

    let full_doc = tokio::task::spawn_blocking(move || -> eliv_core::Result<eliv_core::TranscriptDocument> {
        let Some(path) = eliv_providers::resolve_transcript_path(&session_for_task, profile.as_ref()) else {
            return Ok(eliv_core::TranscriptDocument::empty(
                session_for_task.id,
                session_for_task.harness,
                session_for_task.native_session_id,
            ));
        };

        let normalized = normalize_path(&path);
        let meta = std::fs::metadata(&path)?;
        let file_len = meta.len();
        let modified_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis())
            .unwrap_or(0);

        if let Some(mut cached) = cache_state.transcripts.get(&normalized, file_len, modified_ms) {
            cached.session_id = session_for_task.id;
            return Ok(cached);
        }

        let parsed = eliv_providers::parse_transcript_file(
            session_for_task.harness,
            &session_for_task.id,
            session_for_task.native_session_id,
            &path,
        )?;
        cache_state
            .transcripts
            .put(normalized, file_len, modified_ms, parsed.clone());
        Ok(parsed)
    })
    .await
    .map_err(|e| ApiError::internal(format!("Transcript task failed: {e}")))?
    .map_err(|e| ApiError::internal(format!("Failed to read transcript: {e}")))?;

    // Cache resolved transcript_path back to SQLite if discovered via harness fallback.
    let mut updated_session = None;
    if let Some(ref resolved) = full_doc.source_path
        && session.transcript_path.as_deref() != Some(resolved.as_str())
        && let Ok(Some(u)) = state
            .db
            .update_session_native(&id, None, Some(resolved.as_str()))
    {
        updated_session = Some(u);
    }

    // Opportunistically upgrade auto-titles from parsed transcript metadata (Claude custom/ai-title, Pi session_info).
    let current_ref = updated_session.as_ref().unwrap_or(&session);
    if let Some(u) = crate::titles::on_transcript_loaded(&state, current_ref, &full_doc) {
        updated_session = Some(u);
    }

    if let Some(rec) = updated_session {
        state.broadcast(ServerEvent::SessionUpsert {
            session: state.session_view(rec),
        });
    }

    let limit = query.limit.unwrap_or(40);
    Ok(Json(match (query.around_line, query.after) {
        (Some(line), _) => full_doc.window_at_line(limit, line),
        (None, Some(after)) => full_doc.window_from(limit, after),
        (None, None) => full_doc.window(limit, query.before),
    }))
}

async fn get_project_hooks(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<ProjectHooksView>, ApiError> {
    let project = state
        .db
        .get_project(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Project {id} not found")))?;
    let providers = eliv_providers::inspect_project_all(
        FsPath::new(&project.root_path),
        &state.data_dir,
        state.eliv_exe.as_deref(),
    );
    Ok(Json(ProjectHooksView {
        project_id: project.id,
        providers,
    }))
}

async fn install_project_hook(
    State(state): State<Arc<AppState>>,
    Path((id, harness)): Path<(String, String)>,
) -> Result<Json<ProjectHooksView>, ApiError> {
    let kind = HarnessKind::parse(&harness)
        .ok_or_else(|| ApiError::bad_request(format!("Unknown harness: {harness}")))?;
    let project = state
        .db
        .get_project(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Project {id} not found")))?;
    let exe = state
        .eliv_exe
        .as_deref()
        .ok_or_else(|| ApiError::internal("Could not locate eliv binary"))?;

    eliv_providers::provider_for(kind)
        .install_project_hooks(FsPath::new(&project.root_path), &state.data_dir, exe)
        .map_err(|e| ApiError::bad_request(e.to_string()))?;

    let providers = eliv_providers::inspect_project_all(
        FsPath::new(&project.root_path),
        &state.data_dir,
        Some(exe),
    );
    state.broadcast(ServerEvent::ProjectHooksUpdated {
        project_id: project.id.clone(),
        providers: providers.clone(),
    });
    Ok(Json(ProjectHooksView {
        project_id: project.id,
        providers,
    }))
}

async fn uninstall_project_hook(
    State(state): State<Arc<AppState>>,
    Path((id, harness)): Path<(String, String)>,
) -> Result<Json<ProjectHooksView>, ApiError> {
    let kind = HarnessKind::parse(&harness)
        .ok_or_else(|| ApiError::bad_request(format!("Unknown harness: {harness}")))?;
    let project = state
        .db
        .get_project(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Project {id} not found")))?;

    eliv_providers::provider_for(kind)
        .uninstall_project_hooks(
            FsPath::new(&project.root_path),
            &state.data_dir,
            state.eliv_exe.as_deref(),
        )
        .map_err(|e| ApiError::bad_request(e.to_string()))?;

    let providers = eliv_providers::inspect_project_all(
        FsPath::new(&project.root_path),
        &state.data_dir,
        state.eliv_exe.as_deref(),
    );
    state.broadcast(ServerEvent::ProjectHooksUpdated {
        project_id: project.id.clone(),
        providers: providers.clone(),
    });
    Ok(Json(ProjectHooksView {
        project_id: project.id,
        providers,
    }))
}

#[derive(Debug, Deserialize, Default)]
struct ListDelegationsQuery {
    parent: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct WaitQuery {
    wait: Option<u64>,
}

#[derive(Debug, Deserialize, Default)]
struct InboxQuery {
    wait: Option<u64>,
    via: Option<String>,
}

async fn create_delegation(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateDelegationReq>,
) -> Result<(StatusCode, Json<eliv_core::DelegationRunView>), ApiError> {
    let view = state.delegations.create_delegation(&state, req).await?;
    Ok((StatusCode::CREATED, Json(view)))
}

async fn list_delegations(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ListDelegationsQuery>,
) -> Result<Json<Vec<eliv_core::DelegationRunView>>, ApiError> {
    let list = state
        .delegations
        .list_delegations(&state, query.parent.as_deref())?;
    Ok(Json(list))
}

async fn get_delegation(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(query): Query<WaitQuery>,
) -> Result<Json<eliv_core::DelegationRunView>, ApiError> {
    let view = state
        .delegations
        .get_delegation(&state, &id, query.wait.unwrap_or(0))
        .await?;
    Ok(Json(view))
}

async fn send_delegation_message(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<SendMessageReq>,
) -> Result<Json<SendMessageResp>, ApiError> {
    let resp = state
        .delegations
        .send_message(&state, &id, &req.body)
        .await?;
    Ok(Json(resp))
}

async fn cancel_delegation(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<eliv_core::DelegationRunView>, ApiError> {
    let view = state.delegations.cancel_delegation(&state, &id).await?;
    Ok(Json(view))
}

async fn poll_session_inbox(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(query): Query<InboxQuery>,
) -> Result<Json<InboxPollResp>, ApiError> {
    let wait = query.wait.unwrap_or(25);
    let via = query.via.as_deref().unwrap_or("inbox");
    match state.delegations.poll_inbox(&state, &id, wait, via).await {
        Ok(resp) => Ok(Json(resp)),
        Err(DelegationError::Conflict(msg)) => Err(ApiError {
            status: StatusCode::GONE,
            message: msg,
        }),
        Err(other) => Err(other.into()),
    }
}

#[derive(Debug, Deserialize)]
struct HookIngestReq {
    session_id: String,
    event: Option<String>,
    #[serde(default)]
    payload: serde_json::Value,
}

async fn ingest_hook(
    State(state): State<Arc<AppState>>,
    Path(harness): Path<String>,
    Json(req): Json<HookIngestReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(kind) = HarnessKind::parse(&harness) else {
        return Ok(Json(serde_json::json!({})));
    };
    let Some(mut session) = state
        .db
        .get_session(&req.session_id)
        .map_err(|e| ApiError::internal(e.to_string()))?
    else {
        return Ok(Json(serde_json::json!({})));
    };

    let event_name = req
        .event
        .as_deref()
        .or_else(|| {
            eliv_providers::util::json_str(&req.payload, &["hook_event_name", "hookEventName", "event"])
        })
        .unwrap_or("");

    let norm = eliv_providers::provider_for(kind).normalize_hook(event_name, &req.payload);
    if (kind == HarnessKind::Codex || session.harness == HarnessKind::Codex)
        && (session.harness != kind || session.kind != SessionKind::Delegated
            || matches!((&session.native_session_id, &norm.native_session_id), (Some(id), Some(hook)) if id != hook))
    {
        return Ok(Json(serde_json::json!({})));
    }
    let prev_status = session.status;
    let was_working = prev_status == SessionStatus::Working;

    let mut changed = false;
    let native_changed = norm
        .native_session_id
        .as_deref()
        .is_some_and(|v| session.native_session_id.as_deref() != Some(v));
    let transcript_changed = norm
        .transcript_path
        .as_deref()
        .is_some_and(|v| session.transcript_path.as_deref() != Some(v));
    if (native_changed || transcript_changed)
        && let Ok(Some(updated)) = state.db.update_session_native(
            &session.id,
            norm.native_session_id.as_deref(),
            norm.transcript_path.as_deref(),
        )
    {
        session = updated;
        changed = true;
    }

    if let Some((file_path, tool_name)) = &norm.touched_file {
        record_touched_file(&state, &session, file_path, tool_name.as_deref());
    }

    let (effective_status, subagent_changed) =
        state.apply_subagent_hook(&session.id, session.status, &norm);
    if subagent_changed {
        changed = true;
    }

    if let Some((status, err_msg)) = &effective_status
        && session.status != SessionStatus::Settled
    {
        if let Ok(Some(updated)) = state.db.update_session_status(
            &session.id,
            *status,
            None,
            err_msg.as_deref(),
            norm.record_activity,
        ) {
            session = updated;
            changed = true;
        }
    } else if norm.record_activity
        && let Ok(Some(updated)) = state.db.touch_session_activity(&session.id)
    {
        session = updated;
        changed = true;
    }

    let next_status = effective_status.as_ref().map(|(status, _)| *status);
    if let Some(updated) = crate::titles::on_hook(&state, &session, &norm, next_status) {
        session = updated;
        changed = true;
    }
    if crate::compaction::on_hook(&state, &session, &norm, was_working, next_status) {
        changed = true;
    }

    if session.kind == SessionKind::Interactive && session.parent_session_id.is_none() {
        let pty_alive = state.pty.is_alive(&session.id);
        let finished_work = matches!(prev_status, SessionStatus::Working | SessionStatus::Starting)
            && session.status == SessionStatus::Idle
            && pty_alive;
        if finished_work {
            if state.set_unread_done(&session.id, true) {
                changed = true;
            }
        } else if (session.status != SessionStatus::Idle || !pty_alive)
            && state.set_unread_done(&session.id, false)
        {
            changed = true;
        }
    }

    let hook_output = state
        .delegations
        .handle_hook(&state, &session, prev_status, &norm)
        .await;

    let refresh_cwd = norm.refresh_git.then(|| session.cwd.clone());
    let refresh_sid = session.id.clone();

    if changed {
        let view = state.session_view(session);
        state.broadcast(ServerEvent::SessionUpsert { session: view });
    }

    if let Some(cwd) = refresh_cwd {
        refresh_after_turn(&state, refresh_sid, cwd);
    }
    Ok(Json(hook_output.unwrap_or_else(|| serde_json::json!({}))))
}

pub(crate) fn record_touched_file(
    state: &AppState,
    session: &eliv_core::SessionRecord,
    file_path: &str,
    tool_name: Option<&str>,
) {
    let resolved = resolve_session_file(&session.cwd, file_path);
    if preview::is_mutating_file_tool(tool_name) {
        let _ = state.db.record_session_touched_path(&session.id, &resolved);
        if let Some(repo_root) = eliv_core::git::find_git_root_fast(FsPath::new(&resolved)) {
            let (slug, branch) = eliv_core::workspace::repo_git_identity(FsPath::new(&repo_root));
            let _ = state.db.record_session_repo_with_git(
                &session.id,
                &repo_root,
                slug.as_deref(),
                branch.as_deref(),
            );
        }
    }
    if preview::is_output_artifact_hook(tool_name, &resolved) {
        let project_root = state
            .db
            .get_project(&session.project_id)
            .ok()
            .flatten()
            .map(|p| p.root_path);
        let rel = project_root
            .as_deref()
            .and_then(|root| FsPath::new(&resolved).strip_prefix(root).ok())
            .map(|p| p.to_string_lossy().replace('\\', "/"));
        if let Ok(file_rec) = state.db.upsert_session_file(
            &session.id,
            &resolved,
            rel.as_deref(),
            eliv_core::FileSource::Hook,
            tool_name,
            None,
        ) {
            state.broadcast(ServerEvent::SessionFileAdded {
                session_id: session.id.clone(),
                file: file_rec,
            });
        }
    }
}

pub(crate) fn refresh_after_turn(state: &Arc<AppState>, id: String, cwd: String) {
    crate::pulls::spawn_pr_refresh(state, id.clone(), PrRefresh::TurnEnded);
    state.search.request_session(&id);
    state.usage.request_session(&id);
    state.spawn_git_refresh(id, cwd);
}

pub(crate) fn resolve_session_file(cwd: &str, raw_path: &str) -> String {
    let cleaned = preview::strip_leading_drive_slash(raw_path.trim());
    let p = PathBuf::from(expand_tilde(cleaned));
    if p.is_absolute() {
        normalize_path(&p)
    } else {
        normalize_path(&FsPath::new(cwd).join(p))
    }
}

async fn ws_events(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_events_socket(socket, state))
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
enum EventsClientControl {
    #[serde(rename = "preview.watch")]
    PreviewWatch {
        path: String,
        session_id: Option<String>,
    },
    #[serde(rename = "preview.unwatch")]
    PreviewUnwatch { path: String },
}

async fn handle_events_socket(socket: WebSocket, state: Arc<AppState>) {
    let (mut sender, mut receiver) = socket.split();
    let mut rx = state.events_tx.subscribe();
    let mut watched: std::collections::HashSet<String> = std::collections::HashSet::new();

    let send_task = tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(event) => {
                    if let Ok(text) = serde_json::to_string(&event)
                        && sender.send(Message::Text(text.into())).await.is_err()
                    {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                    debug!(skipped, "events ws lagged");
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    while let Some(Ok(msg)) = receiver.next().await {
        match msg {
            Message::Text(text) => {
                if let Ok(ctrl) = serde_json::from_str::<EventsClientControl>(text.as_str()) {
                    match ctrl {
                        EventsClientControl::PreviewWatch { path, session_id } => {
                            if let Ok(valid) = preview::validate_preview_path(
                                &state,
                                &path,
                                session_id.as_deref(),
                            ) && !watched.contains(&valid.normalized)
                                && let Some(norm) = state.watcher.watch(&valid.canonical)
                            {
                                watched.insert(norm);
                            }
                        }
                        EventsClientControl::PreviewUnwatch { path } => {
                            if watched.remove(&path) {
                                state.watcher.unwatch(&path);
                            }
                        }
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    for path in watched {
        state.watcher.unwatch(&path);
    }
    send_task.abort();
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum PtyServerControl {
    ReplayStart { cols: u16, rows: u16, truncated: bool },
    ReplayEnd,
    Closed { reason: String },
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum PtyClientControl {
    Resize { cols: u16, rows: u16 },
}

async fn ws_pty(
    ws: WebSocketUpgrade,
    Path(id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> Response {
    if state.pty.is_alive(&id) {
        return ws.on_upgrade(move |socket| handle_pty_socket(socket, state, id));
    }
    if let Some(snapshot) = state.profile_updates.replay_snapshot(&id).await {
        return ws.on_upgrade(move |socket| handle_finished_pty_replay(socket, snapshot));
    }
    ApiError::not_found(format!("No live PTY for session {id}")).into_response()
}

async fn handle_finished_pty_replay(socket: WebSocket, snap: eliv_pty::PtyOutputSnapshot) {
    let (mut sender, _receiver) = socket.split();
    if send_pty_replay(&mut sender, snap.snapshot, snap.cols, snap.rows, snap.truncated).await {
        let closed = serde_json::to_string(&PtyServerControl::Closed {
            reason: "pty_exited".to_string(),
        })
        .unwrap_or_default();
        let _ = sender.send(Message::Text(closed.into())).await;
    }
}

async fn handle_pty_socket(socket: WebSocket, state: Arc<AppState>, session_id: String) {
    let Some(attachment) = state.pty.attach(&session_id) else {
        if let Some(snap) = state.profile_updates.replay_snapshot(&session_id).await {
            handle_finished_pty_replay(socket, snap).await;
        }
        return;
    };
    let (mut sender, mut receiver) = socket.split();

    let eliv_pty::PtyAttachment {
        snapshot,
        truncated,
        cols,
        rows,
        rx,
    } = attachment;
    if !send_pty_replay(&mut sender, snapshot, cols, rows, truncated).await {
        return;
    }

    let mut rx = rx;
    let sid_out = session_id.clone();
    let state_out = Arc::clone(&state);
    let send_task = tokio::spawn(async move {
        const MAX_COALESCE_BYTES: usize = 256 * 1024;
        loop {
            match rx.recv().await {
                Ok(first) => {
                    let mut out = first;
                    if let Ok(second) = rx.try_recv() {
                        let mut merged = bytes::BytesMut::with_capacity(out.len() + second.len());
                        merged.extend_from_slice(&out);
                        merged.extend_from_slice(&second);
                        while merged.len() < MAX_COALESCE_BYTES {
                            match rx.try_recv() {
                                Ok(more) => merged.extend_from_slice(&more),
                                Err(_) => break,
                            }
                        }
                        out = merged.freeze();
                    }
                    if sender.send(Message::Binary(out)).await.is_err() {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                    // Output was dropped for this client. ConPTY and TUIs send incremental screen
                    // updates, so a gap garbles the terminal until a full repaint: resync it from a
                    // fresh snapshot instead (the client resets and replays on replay_start).
                    debug!(session_id = %sid_out, skipped, "pty ws lagged; resending snapshot");
                    let Some(fresh) = state_out.pty.attach(&sid_out) else {
                        break;
                    };
                    rx = fresh.rx;
                    let sent = send_pty_replay(
                        &mut sender,
                        fresh.snapshot,
                        fresh.cols,
                        fresh.rows,
                        fresh.truncated,
                    )
                    .await;
                    if !sent {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                    let closed = serde_json::to_string(&PtyServerControl::Closed {
                        reason: "pty_exited".to_string(),
                    })
                    .unwrap_or_default();
                    let _ = sender.send(Message::Text(closed.into())).await;
                    break;
                }
            }
        }
    });

    while let Some(Ok(msg)) = receiver.next().await {
        match msg {
            Message::Binary(bytes) => {
                if !state.pty.write(&session_id, &bytes) {
                    debug!(session_id = %session_id, "dropping input for exited PTY");
                    break;
                }
                // xterm.js answers terminal queries on this same channel; only real typing counts
                // as the user stepping into a delegated child.
                if !bytes.is_empty() && !eliv_pty::is_terminal_protocol_input(&bytes) {
                    state.delegations.on_user_input(&state, &session_id);
                }
            }
            Message::Text(text) => {
                if let Ok(ctrl) = serde_json::from_str::<PtyClientControl>(text.as_str()) {
                    match ctrl {
                        PtyClientControl::Resize { cols, rows } => {
                            let _ = state.pty.resize(&session_id, cols, rows);
                        }
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    send_task.abort();
}

/// Sends `replay_start`, the scrollback snapshot and `replay_end`; the client resets its terminal and
/// replays. Returns `false` once the socket is gone.
async fn send_pty_replay<S>(
    sender: &mut S,
    snapshot: bytes::Bytes,
    cols: u16,
    rows: u16,
    truncated: bool,
) -> bool
where
    S: futures_util::Sink<Message> + Unpin,
{
    let start = serde_json::to_string(&PtyServerControl::ReplayStart {
        cols,
        rows,
        truncated,
    })
    .unwrap_or_default();
    if sender.send(Message::Text(start.into())).await.is_err() {
        return false;
    }
    if !snapshot.is_empty() && sender.send(Message::Binary(snapshot)).await.is_err() {
        return false;
    }
    let end = serde_json::to_string(&PtyServerControl::ReplayEnd).unwrap_or_default();
    sender.send(Message::Text(end.into())).await.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use eliv_core::config::ElivConfig;
    use eliv_core::db::Db;
    use eliv_pty::PtyManager;

    fn test_state() -> (Arc<AppState>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("eliv-srv-imp-{}", ulid::Ulid::new()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Db::open_in_memory().unwrap();
        for (name, harness) in [
            ("claude", eliv_core::HarnessKind::Claude),
            ("agy", eliv_core::HarnessKind::Agy),
            ("pi", eliv_core::HarnessKind::Pi),
            ("shell", eliv_core::HarnessKind::Shell),
        ] {
            db.create_profile(name, &eliv_core::config::ProfileConfig::starter_for(harness))
                .unwrap();
        }
        let state = Arc::new(AppState::new(
            ElivConfig::default(),
            dir.join("config.toml"),
            dir.join("data"),
            None,
            db,
            PtyManager::new(65_536),
            "http://127.0.0.1:7420".to_string(),
        ));
        (state, dir)
    }

    #[tokio::test]
    async fn import_session_is_idempotent_reopens_settled_and_gates_agy_resume() {
        let (state, dir) = test_state();
        let proj_dir = dir.join("repo");
        std::fs::create_dir_all(&proj_dir).unwrap();
        let proj_norm = normalize_path(&proj_dir);
        let project = state
            .db
            .upsert_project("repo", "repo", &proj_norm, None)
            .unwrap();

        // 1. Shell profile cannot import.
        let err = import_session(
            State(Arc::clone(&state)),
            Json(ImportSessionReq {
                project_id: project.id.clone(),
                profile: "shell".to_string(),
                native_session_id: "x".to_string(),
                title: None,
                cwd: None,
                git_branch: None,
                transcript_path: None,
                created_at: None,
                last_activity_at: None,
                settled: false,
                resume: false,
                cols: None,
                rows: None,
            }),
        )
        .await
        .expect_err("shell should fail");
        assert_eq!(err.status, StatusCode::BAD_REQUEST);

        // 2. Agy import with resume=true is gated with 409 Conflict when hooks are not enabled.
        let err = import_session(
            State(Arc::clone(&state)),
            Json(ImportSessionReq {
                project_id: project.id.clone(),
                profile: "agy".to_string(),
                native_session_id: "agy-conv-1".to_string(),
                title: Some("Imported agy".to_string()),
                cwd: Some(proj_norm.clone()),
                git_branch: None,
                transcript_path: None,
                created_at: None,
                last_activity_at: Some(1_700_000_000_000),
                settled: false,
                resume: true,
                cols: None,
                rows: None,
            }),
        )
        .await
        .expect_err("agy resume without hooks should conflict");
        assert_eq!(err.status, StatusCode::CONFLICT);

        // 3. Agy import with resume=false succeeds without spawning PTY or requiring hooks.
        let (status, Json(created)) = import_session(
            State(Arc::clone(&state)),
            Json(ImportSessionReq {
                project_id: project.id.clone(),
                profile: "agy".to_string(),
                native_session_id: "agy-conv-1".to_string(),
                title: Some("Imported agy".to_string()),
                cwd: Some(proj_norm.clone()),
                git_branch: None,
                transcript_path: None,
                created_at: Some(1_699_999_000_000),
                last_activity_at: Some(1_700_000_000_000),
                settled: false,
                resume: false,
                cols: None,
                rows: None,
            }),
        )
        .await
        .expect("read-only import should succeed");
        assert_eq!(status, StatusCode::CREATED);
        assert!(!created.pty_alive);
        assert_eq!(created.session.last_activity_at, 1_700_000_000_000);

        // 4. Settling and re-importing returns the same session ID and reopens it.
        state
            .db
            .set_session_settled(&created.session.id, true)
            .unwrap();
        let (status2, Json(reopened)) = import_session(
            State(Arc::clone(&state)),
            Json(ImportSessionReq {
                project_id: project.id.clone(),
                profile: "agy".to_string(),
                native_session_id: "agy-conv-1".to_string(),
                title: Some("Duplicate title ignored".to_string()),
                cwd: Some(proj_norm),
                git_branch: None,
                transcript_path: None,
                created_at: None,
                last_activity_at: None,
                settled: false,
                resume: false,
                cols: None,
                rows: None,
            }),
        )
        .await
        .expect("idempotent re-import should succeed");
        assert_eq!(status2, StatusCode::OK);
        assert_eq!(reopened.session.id, created.session.id);
        assert_eq!(reopened.session.status, SessionStatus::Idle);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn batch_import_creates_settled_sessions_preserves_branch_and_deduplicates() {
        let (state, dir) = test_state();
        let proj_dir = dir.join("repo");
        std::fs::create_dir_all(&proj_dir).unwrap();
        let proj_norm = normalize_path(&proj_dir);
        let project = state
            .db
            .upsert_project("repo", "repo", &proj_norm, None)
            .unwrap();

        let Json(res1) = import_sessions_batch(
            State(Arc::clone(&state)),
            Json(ImportBatchReq {
                project_id: project.id.clone(),
                settled: true,
                items: vec![
                    ImportBatchItemReq {
                        profile: "claude".to_string(),
                        native_session_id: "c-1".to_string(),
                        title: Some("First run".to_string()),
                        cwd: Some(proj_norm.clone()),
                        git_branch: Some("master".to_string()),
                        transcript_path: None,
                        created_at: Some(1_700_000_000_000),
                        last_activity_at: Some(1_700_000_100_000),
                    },
                    ImportBatchItemReq {
                        profile: "claude".to_string(),
                        native_session_id: "c-2".to_string(),
                        title: Some("Second run".to_string()),
                        cwd: Some(proj_norm.clone()),
                        git_branch: Some("feat/x".to_string()),
                        transcript_path: None,
                        created_at: None,
                        last_activity_at: Some(1_700_000_200_000),
                    },
                    ImportBatchItemReq {
                        profile: "shell".to_string(),
                        native_session_id: "ignored".to_string(),
                        title: None,
                        cwd: None,
                        git_branch: None,
                        transcript_path: None,
                        created_at: None,
                        last_activity_at: None,
                    },
                ],
            }),
        )
        .await
        .expect("batch import");

        assert_eq!(res1.created_count, 2);
        assert_eq!(res1.existing_count, 0);
        assert_eq!(res1.skipped_count, 1);
        assert_eq!(res1.imported[0].session.status, SessionStatus::Settled);
        assert!(res1.imported[0].session.settled_at.is_some());
        assert_eq!(res1.imported[0].session.git_branch.as_deref(), Some("master"));

        // Reopen first session to idle, then re-run settled batch: must NOT re-settle active session.
        state
            .db
            .set_session_settled(&res1.imported[0].session.id, false)
            .unwrap();
        let Json(res2) = import_sessions_batch(
            State(Arc::clone(&state)),
            Json(ImportBatchReq {
                project_id: project.id,
                settled: true,
                items: vec![ImportBatchItemReq {
                    profile: "claude".to_string(),
                    native_session_id: "c-1".to_string(),
                    title: Some("First run".to_string()),
                    cwd: Some(proj_norm),
                    git_branch: Some("master".to_string()),
                    transcript_path: None,
                    created_at: None,
                    last_activity_at: None,
                }],
            }),
        )
        .await
        .expect("dedup batch");

        assert_eq!(res2.created_count, 0);
        assert_eq!(res2.existing_count, 1);
        assert_eq!(res2.imported[0].session.status, SessionStatus::Idle);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn delegation_policy_hooks_inbox_and_parent_cascade_work_end_to_end() {
        let (state, dir) = test_state();
        let proj_dir = dir.join("repo");
        std::fs::create_dir_all(&proj_dir).unwrap();
        let proj_norm = normalize_path(&proj_dir);
        let project = state
            .db
            .upsert_project("repo", "repo", &proj_norm, None)
            .unwrap();

        let parent = state
            .db
            .create_session(NewSession {
                id: "parent-sess",
                project_id: &project.id,
                profile_name: "claude",
                harness: HarnessKind::Claude,
                kind: SessionKind::Interactive,
                parent_session_id: None,
                title: "Parent Session",
                title_source: TitleSource::User,
                status: SessionStatus::Working,
                cwd: &proj_norm,
                native_session_id: None,
                transcript_path: None,
                git: GitSnapshot::default(),
                created_at: None,
                last_activity_at: None,
            })
            .unwrap();

        // 1. Agy target is refused with 400 Bad Request; non-opted-in claude is refused with 403 Forbidden.
        let agy_err = create_delegation(
            State(Arc::clone(&state)),
            Json(CreateDelegationReq {
                profile: "agy".to_string(),
                prompt: "Check docs".to_string(),
                parent_session_id: Some(parent.id.clone()),
                cwd: None,
                title: None,
                model: None,
                effort: None,
                parent_depth: None,
            }),
        )
        .await
        .expect_err("agy should be refused");
        assert_eq!(agy_err.status, StatusCode::BAD_REQUEST);

        let claude_err = create_delegation(
            State(Arc::clone(&state)),
            Json(CreateDelegationReq {
                profile: "claude".to_string(),
                prompt: "Check docs".to_string(),
                parent_session_id: Some(parent.id.clone()),
                cwd: None,
                title: None,
                model: None,
                effort: None,
                parent_depth: None,
            }),
        )
        .await
        .expect_err("claude without opt-in should be forbidden");
        assert_eq!(claude_err.status, StatusCode::FORBIDDEN);

        // 2. Simulate a running Claude delegated child directly (without spawning real binary),
        //    verify PostToolUse additionalContext delivery and Stop completion waking a waiter.
        let child_id = "child-claude-1";
        state
            .db
            .create_session(NewSession {
                id: child_id,
                project_id: &project.id,
                profile_name: "claude",
                harness: HarnessKind::Claude,
                kind: SessionKind::Delegated,
                parent_session_id: Some(&parent.id),
                title: "Audit auth",
                title_source: TitleSource::Auto,
                status: SessionStatus::Working,
                cwd: &proj_norm,
                native_session_id: Some("native-c-1"),
                transcript_path: None,
                git: GitSnapshot::default(),
                created_at: None,
                last_activity_at: None,
            })
            .unwrap();
        state
            .db
            .create_delegation_run(&eliv_core::DelegationRunRecord {
                session_id: child_id.to_string(),
                prompt: "Audit auth".to_string(),
                state: eliv_core::DelegationState::Running,
                model_override: None,
                effort_override: None,
                result_summary: None,
                last_message: None,
                replied_seq: None,
                user_stepped_in: false,
                started_at: eliv_core::now_ms(),
                finished_at: None,
            })
            .unwrap();
        state
            .db
            .insert_delegation_message(child_id, 0, "Audit auth", Some(eliv_core::now_ms()), Some("launch"))
            .unwrap();

        // Turn starts via UserPromptSubmit hook.
        let Json(start_out) = ingest_hook(
            State(Arc::clone(&state)),
            Path("claude".to_string()),
            Json(HookIngestReq {
                session_id: child_id.to_string(),
                event: Some("UserPromptSubmit".to_string()),
                payload: serde_json::json!({"prompt": "Audit auth"}),
            }),
        )
        .await
        .expect("turn start");
        assert_eq!(start_out, serde_json::json!({}));

        // Queue a mid-turn follow-up message directly in DB + live machine (without live PTY).
        let msg = state
            .db
            .enqueue_delegation_message(child_id, "Switch to JWT")
            .unwrap();
        assert_eq!(msg.seq, 1);

        // Polling the session inbox delivers the queued follow-up message and advances the delivery state.
        let Json(inbox_resp) = poll_session_inbox(
            State(Arc::clone(&state)),
            Path(child_id.to_string()),
            Query(InboxQuery {
                wait: Some(1),
                via: Some("claude_rewake".to_string()),
            }),
        )
        .await
        .expect("inbox poll");
        assert_eq!(inbox_resp.messages.len(), 1);
        assert!(inbox_resp.messages[0].text.contains("Switch to JWT"));

        // Now Stop completes the turn and delivers the reply!
        let Json(_) = ingest_hook(
            State(Arc::clone(&state)),
            Path("claude".to_string()),
            Json(HookIngestReq {
                session_id: child_id.to_string(),
                event: Some("Stop".to_string()),
                payload: serde_json::json!({"last_assistant_message": "Audited JWT flow."}),
            }),
        )
        .await
        .expect("stop hook");

        let Json(run_view) = get_delegation(
            State(Arc::clone(&state)),
            Path(child_id.to_string()),
            Query(WaitQuery { wait: Some(1) }),
        )
        .await
        .expect("get delegation");
        assert_eq!(run_view.state, eliv_core::DelegationState::Replied);
        assert_eq!(run_view.result_summary.as_deref(), Some("Audited JWT flow."));
        assert_eq!(run_view.replied_seq, Some(1));

        // 3. Settling parent with cascade_children=true settles the idle child too.
        let _ = update_session(
            State(Arc::clone(&state)),
            Path(parent.id.clone()),
            Json(UpdateSessionReq {
                title: None,
                title_source: None,
                settled: Some(true),
                cascade_children: true,
            }),
        )
        .await
        .expect("cascade settle");
        let child_after = state.db.get_session(child_id).unwrap().unwrap();
        assert_eq!(child_after.status, SessionStatus::Settled);

        // Poll inbox on settled child returns 410 Gone so pi-eliv.ts exits cleanly.
        let gone = poll_session_inbox(
            State(Arc::clone(&state)),
            Path(child_id.to_string()),
            Query(InboxQuery {
                wait: Some(1),
                via: None,
            }),
        )
        .await
        .expect_err("settled inbox should return gone");
        assert_eq!(gone.status, StatusCode::GONE);

        // 4. Reopening the parent reopens its settled child; its run state is untouched.
        let _ = update_session(
            State(Arc::clone(&state)),
            Path(parent.id.clone()),
            Json(UpdateSessionReq {
                title: None,
                title_source: None,
                settled: Some(false),
                cascade_children: false,
            }),
        )
        .await
        .expect("reopen parent");
        let child_reopened = state.db.get_session(child_id).unwrap().unwrap();
        assert_ne!(child_reopened.status, SessionStatus::Settled);
        let run_after = state.db.get_delegation_run(child_id).unwrap().unwrap();
        assert_eq!(run_after.state, eliv_core::DelegationState::Replied);

        // 5. Deleting the parent deletes the delegated child too (no FOREIGN KEY failure).
        let status = delete_session(State(Arc::clone(&state)), Path(parent.id.clone()))
            .await
            .expect("delete parent with child");
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert!(state.db.get_session(&parent.id).unwrap().is_none());
        assert!(state.db.get_session(child_id).unwrap().is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn idle_sweeper_stops_only_quiet_finished_child_terminals() {
        let (state, dir) = test_state();
        let proj_norm = normalize_path(&dir);
        let project = state.db.upsert_project("p", "p", &proj_norm, None).unwrap();
        let now = eliv_core::now_ms();
        let long_ago = now - 20 * 60_000;
        let make_session = |id: &'static str, kind: SessionKind, parent: Option<&'static str>, status: SessionStatus| NewSession {
            id,
            project_id: &project.id,
            profile_name: "pi",
            harness: HarnessKind::Pi,
            kind,
            parent_session_id: parent,
            title: id,
            title_source: TitleSource::Auto,
            status,
            cwd: &proj_norm,
            native_session_id: None,
            transcript_path: None,
            git: GitSnapshot::default(),
            created_at: Some(long_ago),
            last_activity_at: Some(long_ago),
        };
        state
            .db
            .create_session(make_session("parent", SessionKind::Interactive, None, SessionStatus::Idle))
            .unwrap();
        for (id, run_state, status) in [
            ("quiet-failed", eliv_core::DelegationState::Failed, SessionStatus::Error),
            ("still-running", eliv_core::DelegationState::Running, SessionStatus::Working),
        ] {
            state
                .db
                .create_session(make_session(id, SessionKind::Delegated, Some("parent"), status))
                .unwrap();
            state
                .db
                .create_delegation_run(&eliv_core::DelegationRunRecord {
                    session_id: id.to_string(),
                    prompt: "task".to_string(),
                    state: run_state,
                    model_override: None,
                    effort_override: None,
                    result_summary: None,
                    last_message: None,
                    replied_seq: None,
                    user_stepped_in: false,
                    started_at: long_ago,
                    finished_at: (!run_state.is_active()).then_some(long_ago),
                })
                .unwrap();
            // Any hook loads the run into the coordinator, as a live child's hooks would.
            let _ = ingest_hook(
                State(Arc::clone(&state)),
                Path("pi".to_string()),
                Json(HookIngestReq {
                    session_id: id.to_string(),
                    event: Some("eliv_test_noop".to_string()),
                    payload: serde_json::json!({}),
                }),
            )
            .await;
        }
        // Both children have a live terminal; only the quiet finished one qualifies.
        let alive: std::collections::HashSet<String> =
            ["quiet-failed", "still-running"].iter().map(|s| (*s).to_string()).collect();
        let idle = state.delegations.idle_children_to_stop(&state, &alive, 10 * 60_000, now);
        assert_eq!(idle.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(), vec!["quiet-failed"]);
        assert!(idle[0].1 >= 20 * 60_000);

        // Recent activity, no live terminal, or a disabled sweeper (threshold 0) all opt out.
        let none = std::collections::HashSet::new();
        assert!(state.delegations.idle_children_to_stop(&state, &alive, 30 * 60_000, now).is_empty());
        assert!(state.delegations.idle_children_to_stop(&state, &none, 10 * 60_000, now).is_empty());
        assert!(state.delegations.idle_children_to_stop(&state, &alive, 0, now).is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn answers_only_its_own_host_and_origin() {
        let own = own_hosts("http://127.0.0.1:7420");
        let ok = |host: &str, origin: Option<&str>| is_own_request(&own, Some(host), origin, None, true);
        assert!(ok("127.0.0.1:7420", None));
        assert!(ok("localhost:7420", Some("http://localhost:7420")));
        assert!(ok("127.0.0.1:7420", Some("http://127.0.0.1:7420")));
        assert!(!ok("evil.example:7420", None), "a name rebound to 127.0.0.1");
        assert!(!ok("127.0.0.1:7421", None));
        assert!(!ok("127.0.0.1:7420", Some("https://evil.example")));
        assert!(!ok("127.0.0.1:7420", Some("null")), "a sandboxed frame");
        assert!(!is_own_request(&own, None, None, None, true));
        // Browser Sec-Fetch-Site enforcement on /api/* and /ws/*.
        assert!(is_own_request(&own, Some("127.0.0.1:7420"), None, Some("same-origin"), true));
        assert!(is_own_request(&own, Some("127.0.0.1:7420"), None, Some("none"), true));
        assert!(!is_own_request(&own, Some("127.0.0.1:7420"), None, Some("cross-site"), true));
        assert!(!is_own_request(&own, Some("127.0.0.1:7420"), None, Some("same-site"), true));
        // Top-level link navigation to the root UI page remains allowed.
        assert!(is_own_request(&own, Some("127.0.0.1:7420"), None, Some("cross-site"), false));
    }

    #[tokio::test]
    async fn internal_shutdown_requires_matching_env_token() {
        let dir = std::env::temp_dir().join(format!("eliv-shutdown-test-{}", ulid::Ulid::new()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = eliv_core::db::Db::open(&dir.join("eliv.db")).unwrap();
        let pty = eliv_pty::PtyManager::new(1024);
        let cfg = eliv_core::config::ElivConfig::default();

        // Disabled when no shutdown token is configured.
        let mut raw_state = AppState::new(
            cfg.clone(),
            dir.join("config.toml"),
            dir.clone(),
            None,
            db,
            pty,
            "http://127.0.0.1:0".to_string(),
        );
        raw_state.shutdown_token = None;
        let disabled = Arc::new(raw_state);
        let err = internal_shutdown(
            State(Arc::clone(&disabled)),
            Json(InternalShutdownReq {
                token: "anything".to_string(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.status, StatusCode::NOT_FOUND);

        // Enabled with token: wrong token rejected, right token notifies shutdown.
        let db2 = eliv_core::db::Db::open(&dir.join("eliv2.db")).unwrap();
        let pty2 = eliv_pty::PtyManager::new(1024);
        let mut raw_enabled = AppState::new(
            cfg,
            dir.join("config.toml"),
            dir.clone(),
            None,
            db2,
            pty2,
            "http://127.0.0.1:0".to_string(),
        );
        raw_enabled.shutdown_token = Some("ephemeral-secret-token".to_string());
        let enabled = Arc::new(raw_enabled);
        let err = internal_shutdown(
            State(Arc::clone(&enabled)),
            Json(InternalShutdownReq {
                token: "wrong-token".to_string(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.status, StatusCode::FORBIDDEN);

        let notified = enabled.shutdown_notify.notified();
        let ok = internal_shutdown(
            State(Arc::clone(&enabled)),
            Json(InternalShutdownReq {
                token: "ephemeral-secret-token".to_string(),
            }),
        )
        .await
        .unwrap();
        assert_eq!(ok.0["status"], "shutting_down");
        tokio::time::timeout(std::time::Duration::from_millis(200), notified)
            .await
            .expect("shutdown notify should trigger");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn agent_title_update_and_pi_session_info_respect_user_lock() {
        let (state, dir) = test_state();
        let proj_norm = normalize_path(&dir);
        let project = state.db.upsert_project("p1", "p1", &proj_norm, None).unwrap();

        state
            .db
            .create_session(NewSession {
                id: "s-pi",
                project_id: &project.id,
                profile_name: "pi",
                harness: HarnessKind::Pi,
                kind: SessionKind::Interactive,
                parent_session_id: None,
                title: "Pi session",
                title_source: TitleSource::Auto,
                status: SessionStatus::Idle,
                cwd: &proj_norm,
                native_session_id: Some("pi-1"),
                transcript_path: None,
                git: GitSnapshot::default(),
                created_at: Some(1000),
                last_activity_at: Some(2000),
            })
            .unwrap();

        // Live Pi `session_info_changed` hook updates title without bumping last_activity_at.
        let _ = ingest_hook(
            State(Arc::clone(&state)),
            Path("pi".to_string()),
            Json(HookIngestReq {
                session_id: "s-pi".to_string(),
                event: Some("session_info_changed".to_string()),
                payload: serde_json::json!({"sessionName": "Pi /name title", "sessionId": "pi-1"}),
            }),
        )
        .await
        .expect("pi session_info_changed");
        let after_pi = state.db.get_session("s-pi").unwrap().unwrap();
        assert_eq!(after_pi.title, "Pi /name title");
        assert_eq!(after_pi.title_source, TitleSource::Auto);
        assert_eq!(after_pi.last_activity_at, 2000);

        // Agent `eliv title` (title_source: "agent") updates an Auto session and stays Auto.
        let Json(agent_set) = update_session(
            State(Arc::clone(&state)),
            Path("s-pi".to_string()),
            Json(UpdateSessionReq {
                title: Some("Refactor parser".to_string()),
                title_source: Some("agent".to_string()),
                settled: None,
                cascade_children: false,
            }),
        )
        .await
        .expect("agent title");
        assert_eq!(agent_set.session.title, "Refactor parser");
        assert_eq!(agent_set.session.title_source, TitleSource::Auto);

        // Manual UI rename (title_source omitted -> "user") pins as User.
        let Json(user_set) = update_session(
            State(Arc::clone(&state)),
            Path("s-pi".to_string()),
            Json(UpdateSessionReq {
                title: Some("My pinned title".to_string()),
                title_source: None,
                settled: None,
                cascade_children: false,
            }),
        )
        .await
        .expect("user rename");
        assert_eq!(user_set.session.title, "My pinned title");
        assert_eq!(user_set.session.title_source, TitleSource::User);

        // Agent rename on a User-locked session returns 409 Conflict and leaves title untouched.
        let conflict = update_session(
            State(Arc::clone(&state)),
            Path("s-pi".to_string()),
            Json(UpdateSessionReq {
                title: Some("Agent overwrite".to_string()),
                title_source: Some("agent".to_string()),
                settled: None,
                cascade_children: false,
            }),
        )
        .await
        .expect_err("agent overwrite must conflict");
        assert_eq!(conflict.status, StatusCode::CONFLICT);

        // Pi hook cannot overwrite a User-locked session either.
        let _ = ingest_hook(
            State(Arc::clone(&state)),
            Path("pi".to_string()),
            Json(HookIngestReq {
                session_id: "s-pi".to_string(),
                event: Some("session_info_changed".to_string()),
                payload: serde_json::json!({"sessionName": "Ignored rename", "sessionId": "pi-1"}),
            }),
        )
        .await
        .expect("pi ignored");
        assert_eq!(state.db.get_session("s-pi").unwrap().unwrap().title, "My pinned title");

        // Invalid title_source returns 400 Bad Request.
        let bad = update_session(
            State(Arc::clone(&state)),
            Path("s-pi".to_string()),
            Json(UpdateSessionReq {
                title: Some("Nope".to_string()),
                title_source: Some("bogus".to_string()),
                settled: None,
                cascade_children: false,
            }),
        )
        .await
        .expect_err("bad source");
        assert_eq!(bad.status, StatusCode::BAD_REQUEST);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn claude_waiting_clears_on_ask_completion_and_preserves_parallel_subagent_prompt() {
        let (state, dir) = test_state();
        let proj_norm = normalize_path(&dir);
        let project = state.db.upsert_project("p", "p", &proj_norm, None).unwrap();

        let post = |sid: &str, event: &str, payload: serde_json::Value| {
            let state = Arc::clone(&state);
            let sid = sid.to_string();
            let event = event.to_string();
            async move {
                ingest_hook(
                    State(state),
                    Path("claude".to_string()),
                    Json(HookIngestReq {
                        session_id: sid,
                        event: Some(event),
                        payload,
                    }),
                )
                .await
                .expect("ingest hook")
                .0
            }
        };

        // 1. Interactive session: ask/elicitation prompt clears back to Working on PostToolUse
        //    and continues cleanly through subagent spawn and Stop.
        state
            .db
            .create_session(NewSession {
                id: "interactive-claude",
                project_id: &project.id,
                profile_name: "claude",
                harness: HarnessKind::Claude,
                kind: SessionKind::Interactive,
                parent_session_id: None,
                title: "Claude session",
                title_source: TitleSource::Auto,
                status: SessionStatus::Idle,
                cwd: &proj_norm,
                native_session_id: None,
                transcript_path: None,
                git: GitSnapshot::default(),
                created_at: None,
                last_activity_at: None,
            })
            .unwrap();

        post("interactive-claude", "UserPromptSubmit", serde_json::json!({ "prompt": "Ask me" })).await;
        assert_eq!(state.db.get_session("interactive-claude").unwrap().unwrap().status, SessionStatus::Working);

        post(
            "interactive-claude",
            "Notification",
            serde_json::json!({ "notification_type": "elicitation_dialog" }),
        )
        .await;
        assert_eq!(state.db.get_session("interactive-claude").unwrap().unwrap().status, SessionStatus::Waiting);

        post(
            "interactive-claude",
            "PostToolUse",
            serde_json::json!({ "tool_name": "AskUserQuestion" }),
        )
        .await;
        assert_eq!(state.db.get_session("interactive-claude").unwrap().unwrap().status, SessionStatus::Working);

        // Parallel subagents: a1 hits permission_prompt while a2 runs tools and a3 spawns.
        post("interactive-claude", "SubagentStart", serde_json::json!({ "agent_id": "a1" })).await;
        post("interactive-claude", "SubagentStart", serde_json::json!({ "agent_id": "a2" })).await;
        post(
            "interactive-claude",
            "Notification",
            serde_json::json!({ "notification_type": "permission_prompt", "agent_id": "a1" }),
        )
        .await;
        assert_eq!(state.db.get_session("interactive-claude").unwrap().unwrap().status, SessionStatus::Waiting);

        post(
            "interactive-claude",
            "PostToolUse",
            serde_json::json!({ "tool_name": "Read", "agent_id": "a2" }),
        )
        .await;
        assert_eq!(state.db.get_session("interactive-claude").unwrap().unwrap().status, SessionStatus::Waiting);

        post("interactive-claude", "SubagentStart", serde_json::json!({ "agent_id": "a3" })).await;
        assert_eq!(state.db.get_session("interactive-claude").unwrap().unwrap().status, SessionStatus::Waiting);
        assert_eq!(state.active_subagent_count("interactive-claude"), 3);

        // Approving a1 returns the session to Working.
        post(
            "interactive-claude",
            "PostToolUseFailure",
            serde_json::json!({ "tool_name": "Bash", "agent_id": "a1" }),
        )
        .await;
        assert_eq!(state.db.get_session("interactive-claude").unwrap().unwrap().status, SessionStatus::Working);

        for id in ["a1", "a2", "a3"] {
            post("interactive-claude", "SubagentStop", serde_json::json!({ "agent_id": id })).await;
        }
        post("interactive-claude", "Stop", serde_json::json!({})).await;
        assert_eq!(state.db.get_session("interactive-claude").unwrap().unwrap().status, SessionStatus::Idle);

        // 2. Delegated Claude child: queued parent follow-up is held while Waiting and delivered
        //    on the PostToolUse that transitions Waiting back to Working.
        state
            .db
            .create_session(NewSession {
                id: "delegated-claude",
                project_id: &project.id,
                profile_name: "claude",
                harness: HarnessKind::Claude,
                kind: SessionKind::Delegated,
                parent_session_id: Some("interactive-claude"),
                title: "Child",
                title_source: TitleSource::Auto,
                status: SessionStatus::Working,
                cwd: &proj_norm,
                native_session_id: Some("native-dc"),
                transcript_path: None,
                git: GitSnapshot::default(),
                created_at: None,
                last_activity_at: None,
            })
            .unwrap();
        state
            .db
            .create_delegation_run(&eliv_core::DelegationRunRecord {
                session_id: "delegated-claude".to_string(),
                prompt: "Run checks".to_string(),
                state: eliv_core::DelegationState::Running,
                model_override: None,
                effort_override: None,
                result_summary: None,
                last_message: None,
                replied_seq: None,
                user_stepped_in: false,
                started_at: eliv_core::now_ms(),
                finished_at: None,
            })
            .unwrap();
        state
            .db
            .insert_delegation_message("delegated-claude", 0, "Run checks", Some(eliv_core::now_ms()), Some("launch"))
            .unwrap();

        post("delegated-claude", "UserPromptSubmit", serde_json::json!({ "prompt": "Run checks" })).await;
        post(
            "delegated-claude",
            "Notification",
            serde_json::json!({ "notification_type": "permission_prompt" }),
        )
        .await;
        assert_eq!(state.db.get_session("delegated-claude").unwrap().unwrap().status, SessionStatus::Waiting);

        let Json(send_resp) = send_delegation_message(
            State(Arc::clone(&state)),
            Path("delegated-claude".to_string()),
            Json(SendMessageReq {
                body: "Also check lint".to_string(),
            }),
        )
        .await
        .expect("queue follow-up");
        assert_eq!(send_resp.delivery, "queued (waiting for approval)");

        // Resuming via PostToolUse transitions Waiting -> Working and injects the queued follow-up.
        let out = post(
            "delegated-claude",
            "PostToolUse",
            serde_json::json!({ "tool_name": "Bash" }),
        )
        .await;
        assert_eq!(state.db.get_session("delegated-claude").unwrap().unwrap().status, SessionStatus::Working);
        let ctx = out
            .pointer("/hookSpecificOutput/additionalContext")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        assert!(ctx.contains("Also check lint"), "expected follow-up delivery, got: {out}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn codex_delegation_requires_opt_in_and_waits_for_the_latest_reply() {
        use eliv_core::DelegationState;
        use serde_json::json;

        let (state, dir) = test_state();
        let root = normalize_path(&dir);
        let project = state.db.upsert_project("p", "Repo", &root, None).unwrap();
        let mut profile = eliv_core::config::ProfileConfig::starter_for(HarnessKind::Codex);
        profile.env.insert("CODEX_HOME".into(), root.clone());
        state.db.create_profile("codex", &profile).unwrap();
        let denied = create_delegation(State(state.clone()), Json(CreateDelegationReq {
            profile: "codex".into(), prompt: "Test".into(), parent_session_id: None,
            cwd: None, title: None, model: None, effort: None, parent_depth: None,
        })).await.expect_err("Codex is opt-in");
        assert_eq!(denied.status, StatusCode::FORBIDDEN);
        profile.allow_delegation = Some(true);
        state.db.create_profile("opt-in", &profile).unwrap();

        for (id, kind, parent) in [
            ("parent", SessionKind::Interactive, None),
            ("child", SessionKind::Delegated, Some("parent")),
        ] {
            state.db.create_session(NewSession {
                id, project_id: &project.id, profile_name: "opt-in", harness: HarnessKind::Codex,
                kind, parent_session_id: parent, title: "Codex",
                title_source: TitleSource::Auto, status: SessionStatus::Starting, cwd: &root,
                native_session_id: None, transcript_path: None, git: GitSnapshot::default(),
                created_at: None, last_activity_at: None,
            }).unwrap();
        }
        let id = "child";
        state.db.create_delegation_run(&eliv_core::DelegationRunRecord {
            session_id: id.into(), prompt: "Test".into(), state: DelegationState::Running,
            model_override: None, effort_override: None, result_summary: None, last_message: None,
            replied_seq: None, user_stepped_in: false, started_at: eliv_core::now_ms(), finished_at: None,
        }).unwrap();
        state.db.insert_delegation_message(id, 0, "Test", Some(eliv_core::now_ms()), Some("launch")).unwrap();

        let hook = async |event: &str, payload| {
            ingest_hook(State(state.clone()), Path("codex".into()), Json(HookIngestReq {
                session_id: id.into(), event: Some(event.into()), payload,
            })).await.unwrap().0
        };
        let queue = async |text: &str| {
            let blocked = eliv_pty::osc7501::parse_osc7501_body("state=blocked:app=codex").unwrap();
            assert!(state.apply_terminal_status(id, &blocked, true));
            let result = state.delegations.send_message(&state, id, text).await.unwrap();
            assert_eq!(result.delivery, "queued (waiting for approval)");
            let active = eliv_pty::osc7501::parse_osc7501_body("state=working:app=codex").unwrap();
            assert!(state.apply_terminal_status(id, &active, true));
        };

        let native = "0199ed42-4238-7c3b-87a3-38ca8ccad111";
        // Dead, non-queued Starting child with no native thread ID must reject without enqueuing.
        assert!(matches!(
            state.delegations.send_message(&state, id, "Too early").await,
            Err(crate::delegation::DelegationError::Conflict(_))
        ));
        assert!(state.db.list_undelivered_messages(id).unwrap().is_empty());
        hook("UserPromptSubmit", json!({"session_id":native})).await;
        queue("Also check lint").await;
        assert_eq!(hook("PostToolUse", json!({"agent_id":"nested"})).await, json!({}));
        let first = hook("PostToolUse", json!({"session_id":native})).await;
        assert!(first["hookSpecificOutput"]["additionalContext"].as_str().unwrap().contains("Also check lint"));
        queue("Include results").await;
        let stop = hook("Stop", json!({"last_assistant_message":"Partial"})).await;
        assert_eq!(stop["decision"], "block");
        assert!(stop["reason"].as_str().unwrap().contains("Include results"));
        assert_eq!(state.db.get_delegation_run(id).unwrap().unwrap().state, DelegationState::Running);
        hook("Stop", json!({"stop_hook_active":true,"last_assistant_message":"All checks passed"})).await;
        let run = state.db.get_delegation_run(id).unwrap().unwrap();
        assert_eq!(run.state, DelegationState::Replied);
        assert_eq!(run.replied_seq, Some(2));
        assert_eq!(run.result_summary.as_deref(), Some("All checks passed"));
        drop(state);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn codex_links_the_terminal_title_and_tracks_waiting_until_the_turn_finishes() {
        let (state, dir) = test_state();
        let root = normalize_path(&dir);
        let project = state.db.upsert_project("p", "Repo", &root, None).unwrap();
        let mut profile = eliv_core::config::ProfileConfig::starter_for(HarnessKind::Codex);
        profile.env.insert("CODEX_HOME".into(),root.clone());
        state.db.create_profile("codex",&profile).unwrap();
        let id = "codex-live";
        let native = "0199ed42-4238-7c3b-87a3-38ca8ccad111";
        state.db.create_session(NewSession {
            id, project_id: &project.id, profile_name: "codex", harness: HarnessKind::Codex,
            kind: SessionKind::Interactive, parent_session_id: None, title: "Codex",
            title_source: TitleSource::Auto, status: SessionStatus::Idle, cwd: &root,
            native_session_id: None, transcript_path: None, git: GitSnapshot::default(),
            created_at: None, last_activity_at: None,
        }).unwrap();
        let day = dir.join("sessions/2026/12/12");
        std::fs::create_dir_all(&day).unwrap();
        let path = day.join(format!("rollout-2026-12-12T10-15-00-{native}.jsonl"));
        let meta = serde_json::json!({"type":"session_meta","payload":{"id":native,"cwd":root}});
        std::fs::write(&path, format!("{meta}\n")).unwrap();
        let spec = eliv_core::SpawnSpec {
            program: "codex".into(), cwd: dir.clone(), args: Vec::new(), assigned_native_id: None,
            env: [("CODEX_HOME".to_owned(), root.clone())].into(), env_remove: Vec::new(),
        };
        let mut tracker = crate::codex::Tracker::new(&state, id, &spec);
        tracker.title(&format!("{}...", &native[..29]));
        let signal = |status: &str| {
            let event = eliv_pty::osc7501::parse_osc7501_body(&format!("state={status}:app=codex")).unwrap();
            assert!(state.apply_terminal_status(id, &event, true));
            tracker.on_status(&event, true);
        };
        signal("blocked");
        assert_eq!(state.db.get_session(id).unwrap().unwrap().status, SessionStatus::Waiting);
        signal("working");
        signal("done");
        assert!(state.session_attention_of(id).unread_done);
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            loop {
                let session = state.db.get_session(id).unwrap().unwrap();
                if session.native_session_id.as_deref() == Some(native) {
                    assert_eq!(session.transcript_path, Some(normalize_path(&path)));
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        }).await.unwrap();
        // A completed compaction can be the only boundary in the final 256 KiB.
        let completion = serde_json::json!({
            "type": "event_msg", "timestamp": "2026-12-12T12:01:00Z",
            "payload": {"type":"item_completed", "item":{"type":"ContextCompaction"}}
        });
        std::fs::write(&path, format!("{meta}\n{completion}\n")).unwrap();
        let done = eliv_pty::osc7501::parse_osc7501_body("state=done:app=codex").unwrap();
        tracker.on_status(&done, false);
        let wait_for_mark = |expected: bool| {
            let state = Arc::clone(&state);
            async move {
                tokio::time::timeout(std::time::Duration::from_secs(4), async {
                    while state.compaction_of(id).and_then(|c| c.compacted_at).is_some() != expected {
                        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                    }
                }).await.unwrap();
            }
        };
        wait_for_mark(true).await;
        signal("working");
        wait_for_mark(false).await;
        drop(tracker);
        drop(state);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn agy_osc7501_surfaces_waiting_and_coordinates_with_hooks_and_unread_done() {
        use eliv_pty::{Osc7501State, Osc7501Status};

        let (state, dir) = test_state();
        let proj_norm = normalize_path(&dir);
        let project = state.db.upsert_project("p", "Repo", &proj_norm, None).unwrap();
        state
            .db
            .create_session(NewSession {
                id: "agy-live",
                project_id: &project.id,
                profile_name: "agy",
                harness: HarnessKind::Agy,
                kind: SessionKind::Interactive,
                parent_session_id: None,
                title: "Agy session",
                title_source: TitleSource::Auto,
                status: SessionStatus::Idle,
                cwd: &proj_norm,
                native_session_id: None,
                transcript_path: None,
                git: GitSnapshot::default(),
                created_at: None,
                last_activity_at: None,
            })
            .unwrap();

        let osc = |s: Osc7501State, msg: Option<&str>| Osc7501Status {
            state: s,
            kind: (s == Osc7501State::Blocked).then(|| "permission".to_string()),
            app: Some("antigravity".to_string()),
            id: None,
            progress: None,
            message: msg.map(String::from),
        };
        let post_agy = |event: &'static str, payload: serde_json::Value| {
            let st = Arc::clone(&state);
            async move {
                let Json(v) = ingest_hook(
                    State(st),
                    Path("agy".to_string()),
                    Json(HookIngestReq {
                        session_id: "agy-live".to_string(),
                        event: Some(event.to_string()),
                        payload,
                    }),
                )
                .await
                .expect("ingest_hook");
                v
            }
        };

        let mut events_rx = state.events_tx.subscribe();

        // 1. Untrusted folder trust prompt before any hook fires: Idle -> Waiting -> Idle (unread_done stays false).
        assert!(state.apply_terminal_status(
            "agy-live",
            &osc(Osc7501State::Blocked, Some("Trust this folder?")),
            true,
        ));
        assert_eq!(state.db.get_session("agy-live").unwrap().unwrap().status, SessionStatus::Waiting);
        assert!(matches!(
            events_rx.try_recv(),
            Ok(ServerEvent::SessionUpsert { ref session }) if session.session.status == SessionStatus::Waiting
        ));

        assert!(state.apply_terminal_status("agy-live", &osc(Osc7501State::Idle, None), true));
        assert_eq!(state.db.get_session("agy-live").unwrap().unwrap().status, SessionStatus::Idle);
        assert!(!state.session_attention_of("agy-live").unread_done);

        // 2. Normal turn with permission prompt where OSC 7501 Done arrives BEFORE Stop hook.
        post_agy("SessionStart", serde_json::json!({ "conversationId": "c1" })).await;
        post_agy("PreInvocation", serde_json::json!({ "lastUserInput": "run echo" })).await;
        assert_eq!(state.db.get_session("agy-live").unwrap().unwrap().status, SessionStatus::Working);

        // Redundant OSC 7501 Working is a no-op.
        assert!(!state.apply_terminal_status("agy-live", &osc(Osc7501State::Working, None), true));

        // Permission prompt moves session to Waiting immediately.
        assert!(state.apply_terminal_status(
            "agy-live",
            &osc(Osc7501State::Blocked, Some("Approve Bash: echo hi")),
            true,
        ));
        assert_eq!(state.db.get_session("agy-live").unwrap().unwrap().status, SessionStatus::Waiting);

        // Approving returns session to Working immediately (before next PreInvocation).
        assert!(state.apply_terminal_status("agy-live", &osc(Osc7501State::Working, None), true));
        assert_eq!(state.db.get_session("agy-live").unwrap().unwrap().status, SessionStatus::Working);

        // OSC 7501 Done transitions Working -> Idle and sets unread_done.
        assert!(state.apply_terminal_status("agy-live", &osc(Osc7501State::Done, Some("DONE")), true));
        assert_eq!(state.db.get_session("agy-live").unwrap().unwrap().status, SessionStatus::Idle);
        assert!(state.session_attention_of("agy-live").unread_done);

        // Subsequent Stop hook keeps status Idle and preserves unread_done.
        // Note: `pty_alive` is false here because no real PTY was spawned, so verify directly via state
        // before calling Stop, and verify reverse race order (OSC Done after Stop) below.
        state.set_unread_done("agy-live", false);

        // 3. Reverse race order: Stop hook fires before OSC 7501 Done.
        post_agy("PreInvocation", serde_json::json!({ "lastUserInput": "second turn" })).await;
        assert_eq!(state.db.get_session("agy-live").unwrap().unwrap().status, SessionStatus::Working);
        post_agy("Stop", serde_json::json!({ "terminationReason": "NO_TOOL_CALL", "fullyIdle": true })).await;
        assert_eq!(state.db.get_session("agy-live").unwrap().unwrap().status, SessionStatus::Idle);
        state.set_unread_done("agy-live", true);
        // Late OSC 7501 Done & Idle are no-ops and preserve unread_done.
        assert!(!state.apply_terminal_status("agy-live", &osc(Osc7501State::Done, Some("DONE")), true));
        assert!(!state.apply_terminal_status("agy-live", &osc(Osc7501State::Idle, None), true));
        assert!(state.session_attention_of("agy-live").unread_done);

        // 4. Error from OSC 7501 persists across Idle/Clear and surfaces error message.
        post_agy("PreInvocation", serde_json::json!({ "lastUserInput": "third turn" })).await;
        assert!(state.apply_terminal_status(
            "agy-live",
            &osc(Osc7501State::Error, Some("command failed")),
            true,
        ));
        let err_rec = state.db.get_session("agy-live").unwrap().unwrap();
        assert_eq!(err_rec.status, SessionStatus::Error);
        assert_eq!(err_rec.error_message.as_deref(), Some("command failed"));
        assert!(!state.apply_terminal_status("agy-live", &osc(Osc7501State::Idle, None), true));
        assert_eq!(state.db.get_session("agy-live").unwrap().unwrap().status, SessionStatus::Error);

        // 5. Non-agy sessions (shell, claude, pi) ignore OSC 7501 terminal status updates.
        for (sid, profile_name, harness, initial) in [
            ("shell-live", "shell", eliv_core::HarnessKind::Shell, SessionStatus::Idle),
            ("claude-live", "claude", eliv_core::HarnessKind::Claude, SessionStatus::Working),
            ("pi-live", "pi", eliv_core::HarnessKind::Pi, SessionStatus::Working),
        ] {
            state
                .db
                .create_session(NewSession {
                    id: sid,
                    project_id: &project.id,
                    profile_name,
                    harness,
                    kind: SessionKind::Interactive,
                    parent_session_id: None,
                    title: sid,
                    title_source: TitleSource::Auto,
                    status: initial,
                    cwd: &proj_norm,
                    native_session_id: None,
                    transcript_path: None,
                    git: GitSnapshot::default(),
                    created_at: None,
                    last_activity_at: None,
                })
                .unwrap();
            assert!(!state.apply_terminal_status(
                sid,
                &osc(Osc7501State::Blocked, Some("Approve command?")),
                true,
            ));
            assert!(!state.apply_terminal_status(sid, &osc(Osc7501State::Done, None), true));
            assert!(!state.apply_terminal_status(sid, &osc(Osc7501State::Error, Some("boom")), true));
            assert_eq!(state.db.get_session(sid).unwrap().unwrap().status, initial);
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn run_test_git(dir: &std::path::Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    async fn wait_for_session_upsert(
        rx: &mut tokio::sync::broadcast::Receiver<ServerEvent>,
        session_id: &str,
    ) -> eliv_core::SessionView {
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                if let Ok(ServerEvent::SessionUpsert { session }) = rx.recv().await
                    && session.session.id == session_id
                {
                    return session;
                }
            }
        })
        .await
        .expect("timed out waiting for SessionUpsert")
    }

    #[tokio::test]
    async fn changes_mode_persists_per_session_and_drives_wrapper_rail_counts() {
        let (state, dir) = test_state();
        let wrapper = dir.join("ws");
        let main_repo = wrapper.join("repos/app");
        let worktree = wrapper.join("worktrees/fix-counts/app");
        std::fs::create_dir_all(&main_repo).unwrap();
        run_test_git(&wrapper, &["init", "-q", "-b", "main"]);
        run_test_git(&main_repo, &["init", "-q", "-b", "main"]);
        std::fs::write(main_repo.join("base.txt"), "base\n").unwrap();
        run_test_git(&main_repo, &["add", "."]);
        run_test_git(&main_repo, &["commit", "-q", "-m", "init"]);
        run_test_git(
            &main_repo,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "feat/fix-counts",
                worktree.to_str().unwrap(),
            ],
        );
        // Commit 3 lines on the task branch, then add 1 uncommitted working line.
        std::fs::write(worktree.join("committed.txt"), "a\nb\nc\n").unwrap();
        run_test_git(&worktree, &["add", "."]);
        run_test_git(&worktree, &["commit", "-q", "-m", "branch work"]);
        std::fs::write(worktree.join("wip.txt"), "wip\n").unwrap();

        let wrapper_norm = normalize_path(&wrapper);
        let worktree_norm = normalize_path(&worktree);
        let project = state
            .db
            .upsert_project("ws", "ws", &wrapper_norm, None)
            .unwrap();
        state.detect_project_layouts().await;
        state
            .db
            .create_session(NewSession {
                id: "s-wrap",
                project_id: &project.id,
                profile_name: "claude",
                harness: eliv_core::HarnessKind::Claude,
                kind: SessionKind::Interactive,
                parent_session_id: None,
                title: "Wrapper session",
                title_source: TitleSource::User,
                status: SessionStatus::Idle,
                cwd: &wrapper_norm,
                native_session_id: None,
                transcript_path: None,
                git: GitSnapshot::default(),
                created_at: None,
                last_activity_at: None,
            })
            .unwrap();
        state
            .db
            .record_session_repo("s-wrap", &worktree_norm)
            .unwrap();

        // 1. Default without stored mode opens in Branch mode and updates rail work to Branch totals (+4).
        let Json(initial) = get_session_changes(
            State(Arc::clone(&state)),
            Path("s-wrap".to_string()),
            Query(ChangesQuery::default()),
        )
        .await
        .expect("initial changes");
        assert_eq!(initial.layout, "wrapper");
        assert_eq!(initial.mode, "branch");
        assert_eq!((initial.total_files, initial.total_insertions), (2, 4));
        let rec = state.db.get_session("s-wrap").unwrap().unwrap();
        let view = state.session_view(rec);
        let work = view.work.expect("wrapper work");
        assert_eq!((work.label.as_str(), work.files, work.insertions), ("fix-counts", 2, 4));

        // 2. Patching changes_mode="working" persists it and refreshes rail work asynchronously to Working (+1).
        let mut rx = state.events_tx.subscribe();
        let Json(sui) = crate::preferences::patch_session_ui_state(
            State(Arc::clone(&state)),
            Path("s-wrap".to_string()),
            Json(eliv_core::preferences::SessionUiPatch {
                changes_mode: Some(Some("working".to_string())),
                ..eliv_core::preferences::SessionUiPatch::default()
            }),
        )
        .await
        .expect("patch working");
        assert_eq!(sui.changes_mode.as_deref(), Some("working"));
        let updated = wait_for_session_upsert(&mut rx, "s-wrap").await;
        let work = updated.work.expect("working work");
        assert_eq!((work.label.as_str(), work.files, work.insertions), ("fix-counts", 1, 1));

        // 3. Subsequent GET /changes without ?mode= remembers "working".
        let Json(remembered) = get_session_changes(
            State(Arc::clone(&state)),
            Path("s-wrap".to_string()),
            Query(ChangesQuery::default()),
        )
        .await
        .expect("remembered changes");
        assert_eq!(remembered.mode, "working");
        assert_eq!((remembered.total_files, remembered.total_insertions), (1, 1));

        // 4. Explicit read-only ?mode=branch returns Branch totals without clobbering rail work (still Working).
        let Json(peek) = get_session_changes(
            State(Arc::clone(&state)),
            Path("s-wrap".to_string()),
            Query(ChangesQuery {
                mode: Some("branch".to_string()),
            }),
        )
        .await
        .expect("peek branch");
        assert_eq!(peek.mode, "branch");
        assert_eq!((peek.total_files, peek.total_insertions), (2, 4));
        let still_working = state
            .session_view(state.db.get_session("s-wrap").unwrap().unwrap())
            .work
            .expect("still working");
        assert_eq!((still_working.files, still_working.insertions), (1, 1));

        // 5. Removing uncommitted wip leaves a clean working tree: Changes keeps the task repo and rail keeps label with 0 counts.
        std::fs::remove_file(worktree.join("wip.txt")).unwrap();
        let Json(clean) = get_session_changes(
            State(Arc::clone(&state)),
            Path("s-wrap".to_string()),
            Query(ChangesQuery::default()),
        )
        .await
        .expect("clean working");
        assert_eq!(clean.mode, "working");
        assert_eq!(clean.repos.len(), 1);
        assert_eq!(clean.repos[0].task.as_deref(), Some("fix-counts"));
        assert!(clean.repos[0].files.is_empty());
        assert_eq!((clean.total_files, clean.total_insertions), (0, 0));
        let clean_work = state
            .session_view(state.db.get_session("s-wrap").unwrap().unwrap())
            .work
            .expect("clean task label preserved");
        assert_eq!(
            (clean_work.label.as_str(), clean_work.files, clean_work.insertions, clean_work.deletions),
            ("fix-counts", 0, 0, 0)
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn changes_mode_persists_per_session_and_drives_single_repo_rail_counts() {
        let (state, dir) = test_state();
        let repo = dir.join("single");
        std::fs::create_dir_all(&repo).unwrap();
        run_test_git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("base.txt"), "base\n").unwrap();
        run_test_git(&repo, &["add", "."]);
        run_test_git(&repo, &["commit", "-q", "-m", "init"]);
        run_test_git(&repo, &["checkout", "-q", "-b", "feat/single-mode"]);
        // Commit 3 lines on the feature branch, plus 1 untracked working line.
        std::fs::write(repo.join("committed.txt"), "1\n2\n3\n").unwrap();
        run_test_git(&repo, &["add", "."]);
        run_test_git(&repo, &["commit", "-q", "-m", "branch commit"]);
        std::fs::write(repo.join("untracked.txt"), "draft\n").unwrap();

        let repo_norm = normalize_path(&repo);
        let project = state
            .db
            .upsert_project("single", "single", &repo_norm, None)
            .unwrap();
        state
            .db
            .create_session(NewSession {
                id: "s-single",
                project_id: &project.id,
                profile_name: "claude",
                harness: eliv_core::HarnessKind::Claude,
                kind: SessionKind::Interactive,
                parent_session_id: None,
                title: "Single repo session",
                title_source: TitleSource::User,
                status: SessionStatus::Idle,
                cwd: &repo_norm,
                native_session_id: None,
                transcript_path: None,
                git: GitSnapshot::default(),
                created_at: None,
                last_activity_at: None,
            })
            .unwrap();

        // 1. Default opens in Working mode and updates git_insertions to match Working (including untracked line).
        let Json(initial) = get_session_changes(
            State(Arc::clone(&state)),
            Path("s-single".to_string()),
            Query(ChangesQuery::default()),
        )
        .await
        .expect("initial single changes");
        assert_eq!(initial.layout, "single");
        assert_eq!(initial.mode, "working");
        assert_eq!((initial.total_files, initial.total_insertions), (1, 1));
        let rec = state.db.get_session("s-single").unwrap().unwrap();
        assert_eq!(rec.git_branch.as_deref(), Some("feat/single-mode"));
        assert_eq!((rec.git_dirty_files, rec.git_insertions, rec.git_deletions), (Some(1), Some(1), Some(0)));

        // 2. Switching changes_mode="branch" persists it and refreshes git_insertions asynchronously to Branch (+4).
        let mut rx = state.events_tx.subscribe();
        let Json(sui) = crate::preferences::patch_session_ui_state(
            State(Arc::clone(&state)),
            Path("s-single".to_string()),
            Json(eliv_core::preferences::SessionUiPatch {
                changes_mode: Some(Some("branch".to_string())),
                ..eliv_core::preferences::SessionUiPatch::default()
            }),
        )
        .await
        .expect("patch branch");
        assert_eq!(sui.changes_mode.as_deref(), Some("branch"));
        let updated = wait_for_session_upsert(&mut rx, "s-single").await;
        assert_eq!(updated.session.git_branch.as_deref(), Some("feat/single-mode"));
        assert_eq!(
            (
                updated.session.git_dirty_files,
                updated.session.git_insertions,
                updated.session.git_deletions,
            ),
            (Some(2), Some(4), Some(0))
        );

        // 3. Subsequent GET /changes without ?mode= remembers "branch".
        let Json(remembered) = get_session_changes(
            State(Arc::clone(&state)),
            Path("s-single".to_string()),
            Query(ChangesQuery::default()),
        )
        .await
        .expect("remembered single branch");
        assert_eq!(remembered.mode, "branch");
        assert_eq!((remembered.total_files, remembered.total_insertions), (2, 4));

        // 4. Switching back to "working" restores Working counts (+1), and a file edit right after the
        // background refresh finishes is immediately visible to GET /changes (no stale mode-switch handoff).
        let Json(sui) = crate::preferences::patch_session_ui_state(
            State(Arc::clone(&state)),
            Path("s-single".to_string()),
            Json(eliv_core::preferences::SessionUiPatch {
                changes_mode: Some(Some("working".to_string())),
                ..eliv_core::preferences::SessionUiPatch::default()
            }),
        )
        .await
        .expect("patch back to working");
        assert_eq!(sui.changes_mode.as_deref(), Some("working"));
        let back = wait_for_session_upsert(&mut rx, "s-single").await;
        assert_eq!(
            (
                back.session.git_dirty_files,
                back.session.git_insertions,
                back.session.git_deletions,
            ),
            (Some(1), Some(1), Some(0))
        );
        std::fs::remove_file(repo.join("untracked.txt")).unwrap();
        let Json(after_delete) = get_session_changes(
            State(Arc::clone(&state)),
            Path("s-single".to_string()),
            Query(ChangesQuery::default()),
        )
        .await
        .expect("fresh single changes after delete");
        assert_eq!(after_delete.mode, "working");
        assert_eq!((after_delete.total_files, after_delete.total_insertions), (0, 0));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
