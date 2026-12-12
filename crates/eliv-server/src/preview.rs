use crate::state::AppState;
use crate::watcher::{file_mtime_ms, path_key};
use axum::Json;
use axum::body::Body;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use eliv_core::config::{expand_tilde, normalize_path};
use eliv_core::types::{FileSource, ServerEvent};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

const MAX_TEXT_PREVIEW_BYTES: usize = 2 * 1024 * 1024;
const MAX_RAW_PREVIEW_BYTES: u64 = 16 * 1024 * 1024;
const MAX_TREE_ENTRIES: usize = 500;

#[derive(Debug, Deserialize)]
pub struct ProjectTreeQuery {
    pub dir: Option<String>,
    pub show_all: Option<bool>,
    pub root: Option<String>,
    pub session_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct TreeEntry {
    pub name: String,
    pub path: String,
    pub rel_path: String,
    pub is_dir: bool,
    pub size: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct ProjectTreeResponse {
    pub project_id: String,
    pub root_path: String,
    pub dir: String,
    pub entries: Vec<TreeEntry>,
    pub truncated: bool,
}

/// Returns true for mutating file-edit/write tools across Claude, Pi, and Antigravity harnesses.
pub fn is_mutating_file_tool(tool_name: Option<&str>) -> bool {
    let Some(tool) = tool_name else {
        return false;
    };
    matches!(
        tool.trim().to_ascii_lowercase().as_str(),
        "write"
            | "write_file"
            | "write_to_file"
            | "create_file"
            | "edit"
            | "edit_file"
            | "multi_edit"
            | "multiedit"
            | "str_replace_editor"
            | "replace_file_content"
            | "multi_replace_file_content"
            | "patch"
            | "apply_patch"
    )
}

/// Returns true when a hook/transcript mutating tool wrote or edited a deliverable artifact file
/// (e.g. `.md`, `.html`, `.svg`, images) outside internal harness configs and temp scratchpads.
pub fn is_output_artifact_hook(tool_name: Option<&str>, resolved_path: &str) -> bool {
    if !is_mutating_file_tool(tool_name) {
        return false;
    }
    let norm = resolved_path.replace('\\', "/").to_ascii_lowercase();
    if norm.contains("/.claude/")
        || norm.contains("/.codex/")
        || norm.contains("/.gemini/")
        || norm.contains("/.pi/")
        || norm.contains("/.agents/")
        || norm.contains("/appdata/local/temp/claude/")
        || norm.contains("/tmp/claude/")
        || norm.contains("/temp/claude/")
    {
        return false;
    }
    let ext = Path::new(resolved_path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    matches!(
        ext.as_deref(),
        Some(
            "md" | "mdx"
                | "html"
                | "htm"
                | "svg"
                | "png"
                | "jpg"
                | "jpeg"
                | "webp"
                | "gif"
                | "pdf"
                | "mmd"
                | "mermaid"
                | "txt"
        )
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PreviewKind {
    Html,
    Markdown,
    Image,
    Code,
    Binary,
}

#[derive(Debug, Serialize)]
pub struct PreviewFileResponse {
    pub path: String,
    pub rel_path: Option<String>,
    pub name: String,
    pub kind: PreviewKind,
    pub mime: String,
    pub language: Option<String>,
    pub size: u64,
    pub mtime_ms: i64,
    pub content: Option<String>,
    pub truncated: bool,
}

#[derive(Debug, Deserialize)]
pub struct PreviewFileQuery {
    pub path: String,
    pub session_id: Option<String>,
    pub base_file: Option<String>,
    pub raw: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct OpenPreviewReq {
    pub path: String,
    pub line: Option<u32>,
    pub session_id: Option<String>,
    pub base_file: Option<String>,
    pub source: Option<FileSource>,
}

#[derive(Debug, Serialize)]
pub struct OpenPreviewRes {
    pub path: String,
    pub line: Option<u32>,
    pub session_id: String,
}

#[derive(Debug, Deserialize)]
pub struct OpenInEditorReq {
    pub path: String,
    pub line: Option<u32>,
    pub session_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct RevealInExplorerReq {
    pub path: String,
    pub session_id: Option<String>,
}

#[derive(Debug, Serialize)]
struct PreviewErrBody {
    error: String,
}

#[derive(Debug)]
pub struct PreviewApiError {
    status: StatusCode,
    message: String,
}

impl PreviewApiError {
    fn bad_request(msg: impl Into<String>) -> Self {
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
    fn not_found(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: msg.into(),
        }
    }
    fn payload_too_large(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::PAYLOAD_TOO_LARGE,
            message: msg.into(),
        }
    }
    fn internal(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: msg.into(),
        }
    }
}

impl IntoResponse for PreviewApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(PreviewErrBody {
                error: self.message,
            }),
        )
            .into_response()
    }
}

pub struct ValidatedPreview {
    pub canonical: PathBuf,
    pub normalized: String,
    pub rel_path: Option<String>,
}

/// Strips a leading `/` before a Windows drive prefix (e.g. `/C:/dev/foo` -> `C:/dev/foo`).
pub fn strip_leading_drive_slash(raw: &str) -> &str {
    let bytes = raw.as_bytes();
    if bytes.len() >= 3
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b':'
    {
        &raw[1..]
    } else {
        raw
    }
}

/// Splits an optional trailing `:line` or `:line:col` suffix while preserving Windows drive prefixes (e.g. `D:\...`).
pub fn parse_target_with_line(raw: &str) -> (&str, Option<u32>) {
    let trimmed = strip_leading_drive_slash(raw.trim());
    if trimmed.is_empty() {
        return (trimmed, None);
    }
    // Windows drive colon sits at byte index 1 (e.g. `C:\foo`). Never split at index <= 2.
    let min_colon_idx = if trimmed.len() >= 2
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':'
    {
        2
    } else {
        0
    };

    let bytes = trimmed.as_bytes();
    let Some(last_colon) = trimmed.rfind(':') else {
        return (trimmed, None);
    };
    if last_colon <= min_colon_idx {
        return (trimmed, None);
    }
    let tail = &trimmed[last_colon + 1..];
    let Ok(first_num) = tail.parse::<u32>() else {
        return (trimmed, None);
    };
    if first_num == 0 {
        return (trimmed, None);
    }

    let before_last = &trimmed[..last_colon];
    if let Some(prev_colon) = before_last.rfind(':')
        && prev_colon > min_colon_idx
        && bytes[prev_colon] == b':'
        && let Ok(line_num) = before_last[prev_colon + 1..].parse::<u32>()
        && line_num > 0
    {
        return (&trimmed[..prev_colon], Some(line_num));
    }

    (before_last, Some(first_num))
}

/// Resolves a user/CLI/terminal path (possibly relative to `cwd`) into a canonical existing file path.
pub fn resolve_existing_file(raw_path: &str, cwd: Option<&str>) -> Option<PathBuf> {
    resolve_existing_file_with_fallbacks(raw_path, None, cwd, None)
}

/// Resolves a path trying: absolute/tilde, then relative to `base_file`'s parent directory,
/// then `cwd`, then `project_root`. Handles `/C:/...` drive-rooted paths cleanly.
pub fn resolve_existing_file_with_fallbacks(
    raw_path: &str,
    base_file: Option<&str>,
    cwd: Option<&str>,
    project_root: Option<&str>,
) -> Option<PathBuf> {
    let cleaned = strip_leading_drive_slash(raw_path.trim());
    let expanded = expand_tilde(cleaned);
    if expanded.is_empty() {
        return None;
    }
    let candidate = PathBuf::from(&expanded);
    if candidate.is_absolute() {
        return std::fs::canonicalize(&candidate).ok().filter(|p| p.is_file());
    }

    let mut bases: Vec<PathBuf> = Vec::new();
    if let Some(bf) = base_file.map(str::trim).filter(|s| !s.is_empty()) {
        let bf_clean = strip_leading_drive_slash(bf);
        if let Some(parent) = Path::new(bf_clean).parent() {
            bases.push(parent.to_path_buf());
        }
    }
    if let Some(c) = cwd.filter(|s| !s.trim().is_empty()) {
        bases.push(PathBuf::from(c));
    }
    if let Some(root) = project_root.filter(|s| !s.trim().is_empty()) {
        bases.push(PathBuf::from(root));
    }

    for base in bases {
        let joined = base.join(&candidate);
        if let Ok(canon) = std::fs::canonicalize(&joined)
            && canon.is_file()
        {
            return Some(canon);
        }
    }
    std::fs::canonicalize(&candidate).ok().filter(|p| p.is_file())
}

/// Validates that `raw_path` resolves (after symlink canonicalization) to a file within:
/// 1. Any registered non-archived project root,
/// 2. The active session's `cwd` or recorded session repos,
/// 3. Paths explicitly approved via `POST /api/preview/open` (`eliv open`), or
/// 4. Files already captured in `session_files` for `session_id`.
pub fn validate_preview_path(
    state: &AppState,
    raw_path: &str,
    session_id: Option<&str>,
) -> Result<ValidatedPreview, PreviewApiError> {
    validate_preview_path_with_base(state, raw_path, session_id, None)
}

pub fn validate_preview_path_with_base(
    state: &AppState,
    raw_path: &str,
    session_id: Option<&str>,
    base_file: Option<&str>,
) -> Result<ValidatedPreview, PreviewApiError> {
    let session = session_id
        .filter(|id| !id.trim().is_empty())
        .and_then(|id| state.db.get_session(id).ok().flatten());
    let cwd = session.as_ref().map(|s| s.cwd.as_str());
    let project_root = session.as_ref().and_then(|s| {
        state
            .db
            .get_project(&s.project_id)
            .ok()
            .flatten()
            .map(|p| p.root_path)
    });

    let canonical = resolve_existing_file_with_fallbacks(
        raw_path,
        base_file,
        cwd,
        project_root.as_deref(),
    )
    .ok_or_else(|| PreviewApiError::not_found(format!("File not found: {raw_path}")))?;
    let normalized = normalize_path(&canonical);
    let norm_key = path_key(&normalized);

    let projects = state
        .db
        .list_projects(false)
        .map_err(|e| PreviewApiError::internal(e.to_string()))?;

    let mut allowed = false;
    let mut rel_path: Option<String> = None;

    for proj in &projects {
        let proj_canon = std::fs::canonicalize(&proj.root_path)
            .map(|p| normalize_path(&p))
            .unwrap_or_else(|_| proj.root_path.clone());
        if is_within_dir(&norm_key, &path_key(&proj_canon)) {
            allowed = true;
            if rel_path.is_none() {
                rel_path = strip_dir_prefix(&normalized, &proj_canon);
            }
        }
    }

    if let Some(ref sess) = session {
        let cwd_canon = std::fs::canonicalize(&sess.cwd)
            .map(|p| normalize_path(&p))
            .unwrap_or_else(|_| sess.cwd.clone());
        if is_within_dir(&norm_key, &path_key(&cwd_canon)) {
            allowed = true;
            if rel_path.is_none() {
                rel_path = strip_dir_prefix(&normalized, &cwd_canon);
            }
        }
        if !allowed
            && let Ok(repos) = state.db.list_session_repos(&sess.id)
        {
            for repo in repos {
                let repo_canon = std::fs::canonicalize(&repo)
                    .map(|p| normalize_path(&p))
                    .unwrap_or(repo);
                if is_within_dir(&norm_key, &path_key(&repo_canon)) {
                    allowed = true;
                    if rel_path.is_none() {
                        rel_path = strip_dir_prefix(&normalized, &repo_canon);
                    }
                    break;
                }
            }
        }
    }

    if !allowed && state.is_preview_path_approved(&norm_key) {
        allowed = true;
    }

    if !allowed
        && let Some(ref sess) = session
        && let Ok(files) = state.db.list_session_files(&sess.id)
        && files.iter().any(|f| path_key(&f.path) == norm_key)
    {
        allowed = true;
    }

    if !allowed {
        return Err(PreviewApiError::forbidden(
            "Path is outside registered project roots and has not been opened via `eliv open`",
        ));
    }

    Ok(ValidatedPreview {
        canonical,
        normalized,
        rel_path,
    })
}

pub async fn open_preview(
    State(state): State<Arc<AppState>>,
    Json(req): Json<OpenPreviewReq>,
) -> Result<Json<OpenPreviewRes>, PreviewApiError> {
    let (raw_path, parsed_line) = parse_target_with_line(&req.path);
    let line = req.line.or(parsed_line);
    let session_id = req
        .session_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let session = session_id.and_then(|id| state.db.get_session(id).ok().flatten());
    let cwd = session.as_ref().map(|s| s.cwd.as_str());
    let project_root = session.as_ref().and_then(|s| {
        state
            .db
            .get_project(&s.project_id)
            .ok()
            .flatten()
            .map(|p| p.root_path)
    });

    let canonical = resolve_existing_file_with_fallbacks(
        raw_path,
        req.base_file.as_deref(),
        cwd,
        project_root.as_deref(),
    )
    .ok_or_else(|| PreviewApiError::not_found(format!("File not found: {raw_path}")))?;
    let normalized = normalize_path(&canonical);
    let norm_key = path_key(&normalized);

    state.approve_preview_path(norm_key);

    let source = req.source.unwrap_or(FileSource::CliOpen);
    let mut resolved_session_id = String::new();

    if let Some(sess) = session {
        resolved_session_id = sess.id.clone();
        if source == FileSource::CliOpen {
            let project_root = state
                .db
                .get_project(&sess.project_id)
                .ok()
                .flatten()
                .map(|p| p.root_path);
            let rel = project_root
                .as_deref()
                .and_then(|root| strip_dir_prefix(&normalized, root))
                .or_else(|| strip_dir_prefix(&normalized, &sess.cwd));

            if let Ok(file_rec) = state.db.upsert_session_file(
                &sess.id,
                &normalized,
                rel.as_deref(),
                source,
                None,
                line.map(i64::from),
            ) {
                state.broadcast(ServerEvent::SessionFileAdded {
                    session_id: sess.id.clone(),
                    file: file_rec,
                });
            }
        }
    }

    state.broadcast(ServerEvent::PreviewOpen {
        session_id: resolved_session_id.clone(),
        path: normalized.clone(),
        line,
    });

    Ok(Json(OpenPreviewRes {
        path: normalized,
        line,
        session_id: resolved_session_id,
    }))
}

pub async fn get_preview_file(
    State(state): State<Arc<AppState>>,
    Query(query): Query<PreviewFileQuery>,
) -> Result<Response, PreviewApiError> {
    let validated = validate_preview_path_with_base(
        &state,
        &query.path,
        query.session_id.as_deref(),
        query.base_file.as_deref(),
    )?;
    let meta = std::fs::metadata(&validated.canonical)
        .map_err(|e| PreviewApiError::internal(format!("Failed to stat file: {e}")))?;
    let size = meta.len();
    let mtime_ms = file_mtime_ms(&validated.canonical);
    let mime = detect_mime(&validated.canonical);

    if query.raw.unwrap_or(false) {
        if size > MAX_RAW_PREVIEW_BYTES {
            return Err(PreviewApiError::payload_too_large(
                "File exceeds 16 MiB raw preview limit",
            ));
        }
        let path = validated.canonical.clone();
        let bytes = tokio::task::spawn_blocking(move || std::fs::read(&path))
            .await
            .map_err(|e| PreviewApiError::internal(e.to_string()))?
            .map_err(|e| PreviewApiError::internal(format!("Failed to read file: {e}")))?;

        let mut resp = Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime.as_str())
            .header(header::CACHE_CONTROL, "no-store")
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff");

        // Never allow raw SVG or HTML URLs to run scripts under ELIV's own origin.
        if mime.contains("svg") || mime.contains("html") {
            resp = resp.header(header::CONTENT_SECURITY_POLICY, "sandbox");
        }

        return resp
            .body(Body::from(bytes))
            .map_err(|e| PreviewApiError::internal(e.to_string()));
    }

    let name = validated
        .canonical
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| validated.normalized.clone());

    let (ext_kind, ext_lang) = classify_by_path(&validated.canonical, &mime);

    if ext_kind == Some(PreviewKind::Image) {
        return Ok(Json(PreviewFileResponse {
            path: validated.normalized,
            rel_path: validated.rel_path,
            name,
            kind: PreviewKind::Image,
            mime,
            language: None,
            size,
            mtime_ms,
            content: None,
            truncated: false,
        })
        .into_response());
    }

    let path = validated.canonical.clone();
    let (bytes, truncated) = tokio::task::spawn_blocking(move || read_capped(&path, MAX_TEXT_PREVIEW_BYTES))
        .await
        .map_err(|e| PreviewApiError::internal(e.to_string()))?
        .map_err(|e| PreviewApiError::internal(format!("Failed to read file: {e}")))?;

    let (kind, language, content) = match ext_kind {
        Some(k) => (k, ext_lang, Some(String::from_utf8_lossy(&bytes).into_owned())),
        None => {
            if looks_binary(&bytes) {
                (PreviewKind::Binary, None, None)
            } else {
                (
                    PreviewKind::Code,
                    ext_lang,
                    Some(String::from_utf8_lossy(&bytes).into_owned()),
                )
            }
        }
    };

    Ok(Json(PreviewFileResponse {
        path: validated.normalized,
        rel_path: validated.rel_path,
        name,
        kind,
        mime,
        language,
        size,
        mtime_ms,
        content,
        truncated,
    })
    .into_response())
}

pub async fn open_in_editor(
    State(state): State<Arc<AppState>>,
    Json(req): Json<OpenInEditorReq>,
) -> Result<StatusCode, PreviewApiError> {
    let validated = validate_preview_path(&state, &req.path, req.session_id.as_deref())?;
    let template = state.config.ui.editor_command.trim();
    if template.is_empty() {
        return Err(PreviewApiError::bad_request(
            "ui.editor_command is empty in config.toml",
        ));
    }

    let (program_raw, args) = expand_editor_command(template, &validated.normalized, req.line)
        .ok_or_else(|| PreviewApiError::bad_request("Invalid ui.editor_command"))?;
    let program = eliv_providers::util::resolve_binary(&program_raw);

    let mut cmd = std::process::Command::new(&program);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    cmd.spawn().map_err(|err| {
        PreviewApiError::bad_request(format!(
            "Failed to launch editor `{}`: {err}",
            program.display()
        ))
    })?;

    Ok(StatusCode::NO_CONTENT)
}

/// Resolves an existing file or directory path for OS file-manager reveal, falling back to an
/// existing parent directory when a file was deleted (e.g. a deleted file opened in Diff view).
fn resolve_existing_reveal_path(
    raw_path: &str,
    cwd: Option<&str>,
    project_root: Option<&str>,
) -> Option<PathBuf> {
    let cleaned = strip_leading_drive_slash(raw_path.trim());
    let expanded = expand_tilde(cleaned);
    if expanded.is_empty() {
        return None;
    }
    let candidate = PathBuf::from(&expanded);
    let mut attempts: Vec<PathBuf> = Vec::new();
    if candidate.is_absolute() {
        attempts.push(candidate);
    } else {
        if let Some(c) = cwd.filter(|s| !s.trim().is_empty()) {
            attempts.push(PathBuf::from(c).join(&candidate));
        }
        if let Some(root) = project_root.filter(|s| !s.trim().is_empty()) {
            attempts.push(PathBuf::from(root).join(&candidate));
        }
        attempts.push(candidate);
    }

    for path in &attempts {
        if let Ok(canon) = std::fs::canonicalize(path)
            && (canon.is_file() || canon.is_dir())
        {
            return Some(canon);
        }
    }
    for path in &attempts {
        if let Some(parent) = path.parent()
            && let Ok(canon) = std::fs::canonicalize(parent)
            && canon.is_dir()
        {
            return Some(canon);
        }
    }
    None
}

/// Validates that `raw_path` resolves (after symlink canonicalization) to a file or directory
/// within registered projects, session cwd/repos, approved `eliv open` paths, or `session_files`.
pub fn validate_reveal_path(
    state: &AppState,
    raw_path: &str,
    session_id: Option<&str>,
) -> Result<(ValidatedPreview, bool), PreviewApiError> {
    let session = session_id
        .filter(|id| !id.trim().is_empty())
        .and_then(|id| state.db.get_session(id).ok().flatten());
    let cwd = session.as_ref().map(|s| s.cwd.as_str());
    let project_root = session.as_ref().and_then(|s| {
        state
            .db
            .get_project(&s.project_id)
            .ok()
            .flatten()
            .map(|p| p.root_path)
    });

    let canonical = resolve_existing_reveal_path(raw_path, cwd, project_root.as_deref())
        .ok_or_else(|| PreviewApiError::not_found(format!("Path not found: {raw_path}")))?;
    let is_dir = canonical.is_dir();
    let normalized = normalize_path(&canonical);
    let norm_key = path_key(&normalized);

    let projects = state
        .db
        .list_projects(false)
        .map_err(|e| PreviewApiError::internal(e.to_string()))?;

    let mut allowed = false;
    let mut rel_path: Option<String> = None;

    for proj in &projects {
        let proj_canon = std::fs::canonicalize(&proj.root_path)
            .map(|p| normalize_path(&p))
            .unwrap_or_else(|_| proj.root_path.clone());
        if is_within_dir(&norm_key, &path_key(&proj_canon)) {
            allowed = true;
            if rel_path.is_none() {
                rel_path = strip_dir_prefix(&normalized, &proj_canon);
            }
        }
    }

    if let Some(ref sess) = session {
        let cwd_canon = std::fs::canonicalize(&sess.cwd)
            .map(|p| normalize_path(&p))
            .unwrap_or_else(|_| sess.cwd.clone());
        if is_within_dir(&norm_key, &path_key(&cwd_canon)) {
            allowed = true;
            if rel_path.is_none() {
                rel_path = strip_dir_prefix(&normalized, &cwd_canon);
            }
        }
        if !allowed
            && let Ok(repos) = state.db.list_session_repos(&sess.id)
        {
            for repo in repos {
                let repo_canon = std::fs::canonicalize(&repo)
                    .map(|p| normalize_path(&p))
                    .unwrap_or(repo);
                if is_within_dir(&norm_key, &path_key(&repo_canon)) {
                    allowed = true;
                    if rel_path.is_none() {
                        rel_path = strip_dir_prefix(&normalized, &repo_canon);
                    }
                    break;
                }
            }
        }
    }

    if !allowed && state.is_preview_path_approved(&norm_key) {
        allowed = true;
    }

    if !allowed
        && let Some(ref sess) = session
        && let Ok(files) = state.db.list_session_files(&sess.id)
        && files.iter().any(|f| path_key(&f.path) == norm_key)
    {
        allowed = true;
    }

    if !allowed {
        return Err(PreviewApiError::forbidden(
            "Path is outside registered project roots and has not been opened via `eliv open`",
        ));
    }

    Ok((
        ValidatedPreview {
            canonical,
            normalized,
            rel_path,
        },
        is_dir,
    ))
}

#[cfg(any(windows, test))]
fn format_windows_native_path(normalized: &str) -> Result<String, PreviewApiError> {
    let stripped = normalized.strip_prefix(r"\\?\").unwrap_or(normalized);
    let native = if let Some(unc) = stripped
        .strip_prefix(r"UNC\")
        .or_else(|| stripped.strip_prefix("UNC/"))
    {
        format!(r"\\{}", unc.replace('/', r"\"))
    } else {
        stripped.replace('/', r"\")
    };
    if native.contains('"') {
        return Err(PreviewApiError::bad_request("Path contains invalid quote character"));
    }
    Ok(native)
}

#[cfg(any(windows, test))]
fn format_windows_explorer_select_arg(native_path: &str) -> String {
    format!("/select,\"{native_path}\"")
}

/// Explorer splits its own command line on commas and the standard library quotes an argument only when it
/// holds a space, so a folder such as `C:\workspace\a,b` has to be quoted here. A trailing backslash would sit
/// against the closing quote, so it is dropped; a drive root keeps it and needs no quotes.
#[cfg(any(windows, test))]
fn format_windows_explorer_folder_arg(native_path: &str) -> String {
    let trimmed = native_path.trim_end_matches('\\');
    if trimmed.len() == 2 && trimmed.ends_with(':') {
        return format!("{trimmed}\\");
    }
    format!("\"{trimmed}\"")
}

/// Waits for a launcher that exits on its own so it does not linger as a zombie for the daemon's lifetime.
#[cfg(unix)]
fn reap_detached(mut child: std::process::Child) {
    std::thread::spawn(move || {
        let _ = child.wait();
    });
}

pub async fn reveal_in_explorer(
    State(state): State<Arc<AppState>>,
    Json(req): Json<RevealInExplorerReq>,
) -> Result<StatusCode, PreviewApiError> {
    // The path checks canonicalize on disk (possibly a slow or unreachable share) and read SQLite, and the
    // launch spawns a process: none of that belongs on an async worker.
    tokio::task::spawn_blocking(move || {
        let (validated, is_dir) =
            validate_reveal_path(&state, &req.path, req.session_id.as_deref())?;
        launch_file_manager(&validated, is_dir)
    })
    .await
    .map_err(|err| PreviewApiError::internal(err.to_string()))??;
    Ok(StatusCode::NO_CONTENT)
}

fn launch_file_manager(validated: &ValidatedPreview, is_dir: bool) -> Result<(), PreviewApiError> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let native = format_windows_native_path(&validated.normalized)?;
        let mut cmd = std::process::Command::new("explorer.exe");
        cmd.raw_arg(if is_dir {
            format_windows_explorer_folder_arg(&native)
        } else {
            format_windows_explorer_select_arg(&native)
        });
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd.spawn().map_err(|err| {
            PreviewApiError::bad_request(format!("Failed to launch Explorer: {err}"))
        })?;
    }

    #[cfg(target_os = "macos")]
    {
        // Always reveal, never open: `open <dir>` launches a bundle directory such as `Foo.app`.
        let _ = is_dir;
        let mut cmd = std::process::Command::new("open");
        cmd.arg("-R")
            .arg(&validated.canonical)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let child = cmd.spawn().map_err(|err| {
            PreviewApiError::bad_request(format!("Failed to launch Finder: {err}"))
        })?;
        reap_detached(child);
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = if is_dir {
            validated.canonical.as_path()
        } else {
            validated
                .canonical
                .parent()
                .unwrap_or(validated.canonical.as_path())
        };
        let mut cmd = std::process::Command::new("xdg-open");
        cmd.arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let child = cmd.spawn().map_err(|err| {
            PreviewApiError::bad_request(format!("Failed to launch file manager: {err}"))
        })?;
        reap_detached(child);
    }

    Ok(())
}

fn read_capped(path: &Path, limit: usize) -> std::io::Result<(Vec<u8>, bool)> {
    use std::io::Read;
    let file = std::fs::File::open(path)?;
    let mut buf = Vec::new();
    let mut handle = file.take((limit + 1) as u64);
    handle.read_to_end(&mut buf)?;
    let truncated = buf.len() > limit;
    if truncated {
        buf.truncate(limit);
    }
    Ok((buf, truncated))
}

fn looks_binary(bytes: &[u8]) -> bool {
    let probe = &bytes[..bytes.len().min(8192)];
    probe.contains(&0)
}

fn detect_mime(path: &Path) -> String {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "ts" | "tsx" => "text/typescript".to_string(),
        "svelte" => "text/x-svelte".to_string(),
        "rs" => "text/x-rust".to_string(),
        "toml" => "application/toml".to_string(),
        "md" | "markdown" | "mdx" => "text/markdown".to_string(),
        "jsonl" | "ndjson" => "application/x-ndjson".to_string(),
        "svg" => "image/svg+xml".to_string(),
        "html" | "htm" => "text/html".to_string(),
        _ => mime_guess::from_path(path)
            .first_or_octet_stream()
            .essence_str()
            .to_string(),
    }
}

fn classify_by_path(path: &Path, mime: &str) -> (Option<PreviewKind>, Option<String>) {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    match ext.as_str() {
        "html" | "htm" => return (Some(PreviewKind::Html), Some("xml".to_string())),
        "md" | "markdown" | "mdx" => {
            return (Some(PreviewKind::Markdown), Some("markdown".to_string()));
        }
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "avif" | "svg" => {
            return (Some(PreviewKind::Image), None);
        }
        _ => {}
    }

    if mime.starts_with("image/") {
        return (Some(PreviewKind::Image), None);
    }

    let lang = match ext.as_str() {
        "rs" => Some("rust"),
        "ts" | "tsx" | "mts" | "cts" => Some("typescript"),
        "js" | "jsx" | "mjs" | "cjs" => Some("javascript"),
        "svelte" | "xml" | "vue" => Some("xml"),
        "css" => Some("css"),
        "scss" | "sass" => Some("scss"),
        "less" => Some("less"),
        "json" | "jsonc" | "jsonl" | "ndjson" => Some("json"),
        "toml" | "ini" | "cfg" | "conf" => Some("ini"),
        "yaml" | "yml" => Some("yaml"),
        "py" | "pyi" => Some("python"),
        "go" => Some("go"),
        "sh" | "bash" | "zsh" => Some("bash"),
        "ps1" | "psm1" => Some("powershell"),
        "sql" => Some("sql"),
        "c" | "h" => Some("c"),
        "cc" | "cpp" | "cxx" | "hpp" | "hh" => Some("cpp"),
        "cs" => Some("csharp"),
        "java" => Some("java"),
        "kt" | "kts" => Some("kotlin"),
        "rb" => Some("ruby"),
        "php" => Some("php"),
        "lua" => Some("lua"),
        "swift" => Some("swift"),
        "diff" | "patch" => Some("diff"),
        "graphql" | "gql" => Some("graphql"),
        "txt" | "log" | "env" | "gitignore" | "gitattributes" | "editorconfig" => {
            Some("plaintext")
        }
        _ => match file_name.as_str() {
            "dockerfile" => Some("dockerfile"),
            "makefile" => Some("makefile"),
            "cargo.lock" => Some("ini"),
            ".gitignore" | ".gitattributes" | ".env" => Some("plaintext"),
            _ => None,
        },
    };

    if let Some(l) = lang {
        (Some(PreviewKind::Code), Some(l.to_string()))
    } else if mime.starts_with("text/") {
        (Some(PreviewKind::Code), None)
    } else {
        (None, None)
    }
}

fn is_within_dir(file_key: &str, dir_key: &str) -> bool {
    let dir = dir_key.trim_end_matches('/');
    if dir.is_empty() {
        return false;
    }
    if file_key == dir {
        return true;
    }
    file_key.starts_with(dir) && file_key.as_bytes().get(dir.len()) == Some(&b'/')
}

fn strip_dir_prefix(file_path: &str, dir_path: &str) -> Option<String> {
    let f_key = path_key(file_path);
    let d_key = path_key(dir_path);
    let d_trim = d_key.trim_end_matches('/');
    if !is_within_dir(&f_key, d_trim) || f_key.len() <= d_trim.len() {
        return None;
    }
    let norm_slashes = file_path.replace('\\', "/");
    let suffix = norm_slashes.get(d_trim.len() + 1..)?;
    if suffix.is_empty() {
        None
    } else {
        Some(suffix.to_string())
    }
}

/// Splits an editor command template into `(program, args)` without invoking a shell,
/// substituting `{path}` and `{line}` safely even when paths contain spaces.
pub fn expand_editor_command(
    template: &str,
    file_path: &str,
    line: Option<u32>,
) -> Option<(String, Vec<String>)> {
    let tokens = split_command_tokens(template);
    let mut iter = tokens.into_iter();
    let program = iter.next()?;
    let mut args = Vec::new();
    let mut saw_path = false;

    for token in iter {
        if token.contains("{path}") {
            saw_path = true;
        }
        let replaced = match line {
            Some(l) => token
                .replace("{path}", file_path)
                .replace("{line}", &l.to_string()),
            None => token
                .replace(":{line}", "")
                .replace("{path}", file_path)
                .replace("{line}", "1"),
        };
        if !replaced.is_empty() {
            args.push(replaced);
        }
    }

    if !saw_path {
        args.push(file_path.to_string());
    }

    Some((program, args))
}

fn split_command_tokens(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;

    for ch in input.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => current.push(ch),
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch.is_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            None => current.push(ch),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// Lists one directory level inside a registered project (lazy, non-recursive, symlink-checked).
pub async fn get_project_tree(
    State(state): State<Arc<AppState>>,
    AxumPath(project_id): AxumPath<String>,
    Query(query): Query<ProjectTreeQuery>,
) -> Result<Json<ProjectTreeResponse>, PreviewApiError> {
    let project = state
        .db
        .get_project(&project_id)
        .map_err(|e| PreviewApiError::internal(e.to_string()))?
        .ok_or_else(|| PreviewApiError::not_found(format!("Project {project_id} not found")))?;

    let rel_dir = query
        .dir
        .unwrap_or_default()
        .replace('\\', "/")
        .trim_matches('/')
        .to_string();
    if rel_dir.starts_with('/')
        || rel_dir.contains(':')
        || rel_dir.split('/').any(|seg| seg == "..")
    {
        return Err(PreviewApiError::bad_request("Invalid relative directory path"));
    }

    let mut allowed_roots: Vec<String> = state
        .db
        .list_projects(false)
        .map_err(|e| PreviewApiError::internal(e.to_string()))?
        .into_iter()
        .map(|p| p.root_path)
        .collect();
    if let Some(sid) = query.session_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(Some(sess)) = state.db.get_session(sid) {
            allowed_roots.push(sess.cwd);
        }
        if let Ok(repos) = state.db.list_session_repos(sid) {
            allowed_roots.extend(repos);
        }
    }
    let root_path = query
        .root
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|raw| {
            let clean = strip_leading_drive_slash(raw);
            let candidate = PathBuf::from(expand_tilde(clean));
            if candidate.is_absolute() {
                normalize_path(&candidate)
            } else {
                normalize_path(&Path::new(&project.root_path).join(candidate))
            }
        })
        .unwrap_or_else(|| project.root_path.clone());
    let root_path_resp = root_path.clone();
    let rel_dir_resp = rel_dir.clone();
    let show_all = query.show_all.unwrap_or(false);

    let (entries, truncated) = tokio::task::spawn_blocking(move || {
        list_single_directory(&root_path, &rel_dir, &allowed_roots, show_all)
    })
    .await
    .map_err(|e| PreviewApiError::internal(format!("Tree task failed: {e}")))??;

    Ok(Json(ProjectTreeResponse {
        project_id: project.id,
        root_path: root_path_resp,
        dir: rel_dir_resp,
        entries,
        truncated,
    }))
}

fn list_single_directory(
    root_path: &str,
    rel_dir: &str,
    allowed_roots: &[String],
    show_all: bool,
) -> Result<(Vec<TreeEntry>, bool), PreviewApiError> {
    let base = PathBuf::from(root_path);
    let target = if rel_dir.is_empty() {
        base.clone()
    } else {
        base.join(rel_dir)
    };
    let canonical = std::fs::canonicalize(&target)
        .map_err(|_| PreviewApiError::not_found(format!("Directory not found: {rel_dir}")))?;
    if !canonical.is_dir() {
        return Err(PreviewApiError::bad_request("Path is not a directory"));
    }

    let canon_key = path_key(&normalize_path(&canonical));
    let within_registered = allowed_roots.iter().any(|r| {
        let root_canon = std::fs::canonicalize(r)
            .map(|p| normalize_path(&p))
            .unwrap_or_else(|_| r.clone());
        is_within_dir(&canon_key, &path_key(&root_canon))
    });
    if !within_registered {
        return Err(PreviewApiError::forbidden(
            "Directory resolves outside registered project roots",
        ));
    }

    let read_dir = std::fs::read_dir(&canonical)
        .map_err(|e| PreviewApiError::internal(format!("Failed to read directory: {e}")))?;

    let mut entries = Vec::new();
    for item in read_dir.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        if !show_all && is_default_ignored_dir_entry(&name) {
            continue;
        }
        let item_path = item.path();
        let meta = std::fs::metadata(&item_path).ok();
        let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
        let size = if is_dir { None } else { meta.map(|m| m.len()) };
        let entry_rel = if rel_dir.is_empty() {
            name.clone()
        } else {
            format!("{rel_dir}/{name}")
        };
        entries.push(TreeEntry {
            name,
            path: normalize_path(&item_path),
            rel_path: entry_rel,
            is_dir,
            size,
        });
    }

    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });

    let truncated = entries.len() > MAX_TREE_ENTRIES;
    entries.truncate(MAX_TREE_ENTRIES);
    Ok((entries, truncated))
}

fn is_default_ignored_dir_entry(name: &str) -> bool {
    matches!(
        name,
        ".git" | "node_modules" | "target" | "__pycache__" | ".venv" | ".next" | ".turbo"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use eliv_core::config::ElivConfig;
    use eliv_core::db::Db;
    use eliv_pty::PtyManager;

    #[test]
    fn parses_windows_and_posix_paths_with_lines() {
        assert_eq!(
            parse_target_with_line(r"C:\workspace\app\src\main.rs:42:10"),
            (r"C:\workspace\app\src\main.rs", Some(42))
        );
        assert_eq!(
            parse_target_with_line("/C:/workspace/projects/app/brief.md:19"),
            ("C:/workspace/projects/app/brief.md", Some(19))
        );
        assert_eq!(
            parse_target_with_line(r"C:\workspace\app\src\main.rs:42"),
            (r"C:\workspace\app\src\main.rs", Some(42))
        );
        assert_eq!(
            parse_target_with_line(r"C:\workspace\app\src\main.rs"),
            (r"C:\workspace\app\src\main.rs", None)
        );
        assert_eq!(
            parse_target_with_line("src/core/api.ts:18"),
            ("src/core/api.ts", Some(18))
        );
        assert_eq!(parse_target_with_line("README.md"), ("README.md", None));
    }

    #[test]
    fn expands_editor_command_safely() {
        let (prog, args) =
            expand_editor_command("code -g {path}:{line}", r"D:\my repo\file.ts", Some(24))
                .expect("expand");
        assert_eq!(prog, "code");
        assert_eq!(args, vec!["-g", r"D:\my repo\file.ts:24"]);

        let (prog2, args2) =
            expand_editor_command("code -g {path}:{line}", r"D:\my repo\file.ts", None)
                .expect("expand");
        assert_eq!(prog2, "code");
        assert_eq!(args2, vec!["-g", r"D:\my repo\file.ts"]);
    }

    #[test]
    fn validates_preview_scope_and_approval() {
        let base = std::env::temp_dir().join(format!("eliv-pv-test-{}", ulid::Ulid::new()));
        let proj_dir = base.join("proj");
        let outside_dir = base.join("outside");
        std::fs::create_dir_all(&proj_dir).expect("proj");
        std::fs::create_dir_all(&outside_dir).expect("outside");

        let inside_file = proj_dir.join("notes.md");
        let outside_file = outside_dir.join("secret.txt");
        std::fs::write(&inside_file, "# Hello").expect("write inside");
        std::fs::write(&outside_file, "outside").expect("write outside");

        let db = Db::open_in_memory().expect("db");
        db.upsert_project("p1", "proj", &normalize_path(&proj_dir), None)
            .expect("upsert");

        let state = AppState::new(
            ElivConfig::default(),
            base.join("config.toml"),
            base.clone(),
            None,
            db,
            PtyManager::new(1024),
            "http://127.0.0.1:7420".to_string(),
        );

        let ok = validate_preview_path(&state, &inside_file.to_string_lossy(), None)
            .expect("inside project should be allowed");
        assert_eq!(ok.rel_path.as_deref(), Some("notes.md"));

        let err = validate_preview_path(&state, &outside_file.to_string_lossy(), None);
        assert!(err.is_err(), "outside file must be rejected before approval");

        let outside_norm = normalize_path(&outside_file);
        state.approve_preview_path(path_key(&outside_norm));
        assert!(
            validate_preview_path(&state, &outside_file.to_string_lossy(), None).is_ok(),
            "explicitly approved file should be allowed"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn output_artifact_hook_filter_skips_reads_code_and_harness_dirs() {
        assert!(is_output_artifact_hook(Some("Write"), "/repo/docs/guide.md"));
        assert!(is_output_artifact_hook(Some("Edit"), "/repo/reports/summary.md"));
        assert!(is_output_artifact_hook(Some("write_file"), "C:/repo/page.html"));
        assert!(is_output_artifact_hook(Some("Edit"), "C:/repo/designs.html"));
        assert!(is_output_artifact_hook(Some("Write"), "/repo/out/chart.svg"));

        assert!(!is_output_artifact_hook(Some("Read"), "/repo/README.md"));
        assert!(!is_output_artifact_hook(Some("Write"), "/repo/src/main.rs"));
        assert!(!is_output_artifact_hook(Some("Edit"), "/repo/src/main.rs"));
        assert!(!is_output_artifact_hook(Some("Write"), "/repo/.claude/skills/lint/SKILL.md"));
        assert!(!is_output_artifact_hook(
            Some("Write"),
            r"C:\Users\me\.claude\projects\foo\memory\MEMORY.md"
        ));
        assert!(!is_output_artifact_hook(
            Some("Write"),
            r"C:\Users\me\AppData\Local\Temp\claude\abc\sess\scratchpad\tmp.html"
        ));
    }

    #[test]
    fn single_dir_tree_sorts_dirs_first_and_skips_heavy_noise() {
        let base = std::env::temp_dir().join(format!("eliv-tree-test-{}", ulid::Ulid::new()));
        std::fs::create_dir_all(base.join("src")).expect("src");
        std::fs::create_dir_all(base.join(".git")).expect(".git");
        std::fs::create_dir_all(base.join("node_modules")).expect("nm");
        std::fs::write(base.join("README.md"), "# Hi").expect("readme");
        std::fs::write(base.join(".gitignore"), "target\n").expect("gi");

        let root = normalize_path(&base);
        let (entries, truncated) =
            list_single_directory(&root, "", std::slice::from_ref(&root), false).expect("tree");
        assert!(!truncated);
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["src", ".gitignore", "README.md"]);
        assert!(entries[0].is_dir);
        assert!(!entries[1].is_dir);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn validates_reveal_scope_for_files_dirs_and_deleted_files() {
        let base = std::env::temp_dir().join(format!("eliv-reveal-test-{}", ulid::Ulid::new()));
        let proj_dir = base.join("proj");
        let sub_dir = proj_dir.join("sub dir");
        let outside_dir = base.join("outside");
        std::fs::create_dir_all(&sub_dir).expect("sub_dir");
        std::fs::create_dir_all(&outside_dir).expect("outside");

        let inside_file = sub_dir.join("notes.md");
        let outside_file = outside_dir.join("secret.txt");
        std::fs::write(&inside_file, "# Hello").expect("write inside");
        std::fs::write(&outside_file, "outside").expect("write outside");

        let db = Db::open_in_memory().expect("db");
        db.upsert_project("p1", "proj", &normalize_path(&proj_dir), None)
            .expect("upsert");

        let state = AppState::new(
            ElivConfig::default(),
            base.join("config.toml"),
            base.clone(),
            None,
            db,
            PtyManager::new(1024),
            "http://127.0.0.1:7420".to_string(),
        );

        let (file_ok, file_is_dir) =
            validate_reveal_path(&state, &inside_file.to_string_lossy(), None)
                .expect("inside file allowed");
        assert!(!file_is_dir);
        assert_eq!(file_ok.rel_path.as_deref(), Some("sub dir/notes.md"));

        let (_dir_ok, dir_is_dir) =
            validate_reveal_path(&state, &sub_dir.to_string_lossy(), None)
                .expect("inside dir allowed");
        assert!(dir_is_dir);

        let deleted_inside = sub_dir.join("removed.rs");
        let (_del_ok, del_is_dir) =
            validate_reveal_path(&state, &deleted_inside.to_string_lossy(), None)
                .expect("deleted file inside project falls back to parent dir");
        assert!(del_is_dir);

        assert!(
            validate_reveal_path(&state, &outside_file.to_string_lossy(), None).is_err(),
            "outside file must be rejected"
        );
        assert!(
            validate_reveal_path(&state, &outside_dir.to_string_lossy(), None).is_err(),
            "outside dir must be rejected"
        );
        let deleted_outside = outside_dir.join("gone.txt");
        assert!(
            validate_reveal_path(&state, &deleted_outside.to_string_lossy(), None).is_err(),
            "deleted file outside project must still be rejected"
        );

        let outside_norm = normalize_path(&outside_file);
        state.approve_preview_path(path_key(&outside_norm));
        let (_approved_ok, approved_is_dir) =
            validate_reveal_path(&state, &outside_file.to_string_lossy(), None)
                .expect("approved file should be revealable");
        assert!(!approved_is_dir);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn formats_windows_explorer_paths_safely() {
        assert_eq!(
            format_windows_native_path(r"\\?\D:\my repo\file.ts").expect("strip verbatim"),
            r"D:\my repo\file.ts"
        );
        assert_eq!(
            format_windows_native_path(r"\\?\UNC\server\share\dir/file.txt").expect("unc"),
            r"\\server\share\dir\file.txt"
        );
        assert_eq!(
            format_windows_explorer_select_arg(r"D:\my repo\a, b.ts"),
            r#"/select,"D:\my repo\a, b.ts""#
        );
        assert!(format_windows_native_path(r#"D:\bad"name.txt"#).is_err());
        // A folder is quoted whole: Explorer would split an unquoted `a,b` at the comma.
        assert_eq!(format_windows_explorer_folder_arg(r"C:\workspace\a,b"), r#""C:\workspace\a,b""#);
        assert_eq!(format_windows_explorer_folder_arg(r"D:\my repo\"), r#""D:\my repo""#);
        assert_eq!(format_windows_explorer_folder_arg(r"\\server\my share\"), r#""\\server\my share""#);
        assert_eq!(format_windows_explorer_folder_arg(r"D:\"), r"D:\");
    }

    #[test]
    fn filters_internal_codex_files_from_output_artifacts() {
        assert!(!is_output_artifact_hook(
            Some("apply_patch"),
            r"C:\Users\dev\.codex\memory.md"
        ));
        assert!(!is_output_artifact_hook(
            Some("apply_patch"),
            "/repo/.codex/notes.md"
        ));
        assert!(is_output_artifact_hook(
            Some("apply_patch"),
            "/repo/docs/design.md"
        ));
    }
}
