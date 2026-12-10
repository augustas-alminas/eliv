//! Files attached to a session draft over HTTP (`docs/api.md` "Draft attachments"), and the folder they live in
//! once the draft's session runs. The rules (names, limits, the prompt block) are in `eliv_core::attachments`; this
//! module streams files into `<data_dir>/attachments/<draft-id>/`, resolves that folder for a launch or a resume, and
//! deletes it when nothing reads it any more.

use crate::routes::ApiError;
use crate::state::AppState;
use axum::Json;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use eliv_core::attachments::{
    ATTACHMENT_MAX_BYTES, DRAFT_ATTACHMENTS_MAX_COUNT, NewAttachment, attachment_dir, attachment_limit_problem,
    attachments_root, is_plain_id, sanitize_attachment_name, unique_attachment_name,
};
use eliv_core::types::ServerEvent;
use eliv_core::{AttachmentRecord, CoreError, DraftRecord};
use eliv_providers::claude::ClaudeProvider;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tracing::warn;

/// How many names past a clash to try before giving up on a free one.
const NAME_ATTEMPTS: usize = 64;

/// Serializes the brief check-and-create of a unique file name so concurrent uploads with names that differ only by
/// letter case cannot both reserve disk entries on a case-sensitive filesystem before colliding in SQLite.
static NAME_RESERVE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn core_error(err: CoreError) -> ApiError {
    match err {
        CoreError::InvalidInput(msg) => ApiError::bad_request(msg),
        CoreError::NotFound(msg) => ApiError::not_found(msg),
        other => ApiError::internal(other.to_string()),
    }
}

/// The absolute folder for `attachments_id` (a relative `--data-dir` made absolute, without any Windows `\\?\`
/// verbatim prefix), or `None` for an ID that names no folder.
pub(crate) fn folder_path(state: &AppState, attachments_id: &str) -> Option<PathBuf> {
    let dir = attachment_dir(&state.data_dir, attachments_id)?;
    let abs = std::path::absolute(&dir).unwrap_or(dir);
    Some(PathBuf::from(display_path(&abs)))
}

/// A path as a harness should read it: no `\\?\` prefix, which some tools do not understand.
pub(crate) fn display_path(path: &FsPath) -> String {
    let text = path.to_string_lossy();
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(local) = text.strip_prefix(r"\\?\") {
        local.to_string()
    } else {
        text.into_owned()
    }
}

/// The folder a session reads its attachments from, while it still exists (passed through Claude's per-session
/// settings or `agy`'s `--add-dir`). Left out when `binary` is a batch shim and the path holds a character `cmd.exe`
/// would read as syntax (`eliv_providers::batch_shim_unsafe_char`): the session then resumes without its attachments.
pub(crate) fn resume_folder(state: &AppState, session_id: &str, binary: &str) -> Option<PathBuf> {
    let attachments_id = state.db.session_attachments_id(session_id).ok().flatten()?;
    let dir = folder_path(state, &attachments_id).filter(|dir| dir.is_dir())?;
    let program = eliv_providers::util::resolve_binary(binary);
    if eliv_providers::is_batch_shim(&program)
        && let Some(ch) = eliv_providers::batch_shim_unsafe_char(&dir.to_string_lossy())
    {
        warn!(session_id, ?ch, "resuming without attachments: their folder cannot pass through a batch file");
        return None;
    }
    Some(dir)
}

/// Deletes the folder `attachments_id`, and the Claude settings that list it, in the background unless a draft or an
/// unsettled session still reads it.
pub(crate) fn release_folder(state: &AppState, attachments_id: &str) {
    match state.db.attachments_in_use(attachments_id) {
        Ok(false) => {}
        Ok(true) => return,
        Err(err) => {
            warn!(attachments_id, error = %err, "could not tell whether an attachment folder is in use");
            return;
        }
    }
    if let Some(dir) = folder_path(state, attachments_id) {
        let settings = ClaudeProvider::attachment_settings_path(&state.data_dir, attachments_id);
        remove_in_background(dir, settings);
    }
}

/// Releases the attachment folder of a session that was just settled or is about to be forgotten.
pub(crate) fn release_session_folder(state: &AppState, session_id: &str) {
    if let Ok(Some(attachments_id)) = state.db.session_attachments_id(session_id) {
        release_folder(state, &attachments_id);
    }
}

/// At start-up, deletes every attachment folder, and every Claude settings file for one, that no draft and no
/// unsettled session reads: left behind by a crash, or by a session settled while the daemon was down.
pub fn spawn_startup_sweep(state: &Arc<AppState>) {
    let state = Arc::clone(state);
    tokio::task::spawn_blocking(move || {
        let root = attachments_root(&state.data_dir);
        let settings_dir = ClaudeProvider::attachment_settings_dir(&state.data_dir);
        let dirs = std::fs::read_dir(&root).ok();
        let settings = std::fs::read_dir(&settings_dir).ok();
        if dirs.is_none() && settings.is_none() {
            return;
        }
        let in_use = match state.db.attachments_ids_in_use() {
            Ok(ids) => ids,
            Err(err) => {
                warn!(error = %err, "attachment sweep skipped");
                return;
            }
        };
        for entry in dirs.into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
            if is_dir && is_plain_id(&name) && !in_use.contains(&name) {
                remove_dir(&entry.path());
            }
        }
        for entry in settings.into_iter().flatten().flatten() {
            let path = entry.path();
            let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            if path.extension().is_some_and(|ext| ext == "json") && is_plain_id(&stem) && !in_use.contains(&stem) {
                remove_file(&path);
            }
        }
    });
}

fn remove_in_background(dir: PathBuf, settings: PathBuf) {
    let remove = move || {
        remove_dir(&dir);
        remove_file(&settings);
    };
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => {
            handle.spawn_blocking(remove);
        }
        Err(_) => remove(),
    }
}

fn remove_file(path: &FsPath) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => warn!(file = %path.display(), error = %err, "could not delete an attachment settings file"),
    }
}

fn remove_dir(dir: &FsPath) {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => {}
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => warn!(dir = %dir.display(), error = %err, "could not delete an attachment folder"),
    }
}

/// The draft, while its attachments may still change: `404` when it is gone, `409` while it is starting.
fn editable_draft(state: &AppState, draft_id: &str) -> Result<DraftRecord, ApiError> {
    if state.launch_prompts.is_claimed(draft_id) {
        return Err(ApiError::conflict("This draft is starting; its attachments can no longer change."));
    }
    state
        .db
        .get_draft(draft_id)
        .map_err(core_error)?
        .ok_or_else(|| ApiError::not_found(format!("Draft {draft_id} not found")))
}

async fn draft_folder(state: &AppState, draft_id: &str) -> Result<PathBuf, ApiError> {
    let dir = folder_path(state, draft_id)
        .ok_or_else(|| ApiError::bad_request(format!("Draft {draft_id} cannot hold files")))?;
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|err| ApiError::internal(format!("Could not create the attachment folder: {err}")))?;
    Ok(dir)
}

fn broadcast_draft(state: &AppState, draft_id: &str) {
    if let Ok(Some(draft)) = state.db.get_draft(draft_id) {
        state.broadcast(ServerEvent::DraftUpsert { draft });
    }
}

/// Creates a new file in `dir` under `name`, or under `name (2)`… when the draft or the folder already has one
/// (case-insensitively, so concurrent uploads cannot collide in SQLite on case-sensitive filesystems).
async fn create_unique_file(
    dir: &FsPath,
    name: &str,
    existing: &[AttachmentRecord],
) -> Result<(PathBuf, String, tokio::fs::File), ApiError> {
    let _guard = NAME_RESERVE_LOCK.lock().await;
    let mut taken: Vec<String> = existing.iter().map(|a| a.name.clone()).collect();
    if let Ok(mut entries) = tokio::fs::read_dir(dir).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            taken.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    for _ in 0..NAME_ATTEMPTS {
        let candidate = unique_attachment_name(name, &taken);
        let path = dir.join(&candidate);
        match tokio::fs::OpenOptions::new().write(true).create_new(true).open(&path).await {
            Ok(file) => return Ok((path, candidate, file)),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => taken.push(candidate),
            Err(err) => return Err(ApiError::internal(format!("Could not store the file: {err}"))),
        }
    }
    Err(ApiError::conflict("Could not find a free name for the file. Rename it and try again."))
}

fn too_large() -> ApiError {
    ApiError::payload_too_large(format!("A file can be at most {} MiB", ATTACHMENT_MAX_BYTES / (1024 * 1024)))
}

/// Writes `chunks` to `file`, refusing more than `cap` bytes ([`ATTACHMENT_MAX_BYTES`]); returns the size written.
async fn write_upload<S, E>(mut file: tokio::fs::File, mut chunks: S, cap: u64) -> Result<u64, ApiError>
where
    S: futures_util::Stream<Item = Result<bytes::Bytes, E>> + Unpin,
    E: std::fmt::Display,
{
    let mut written: u64 = 0;
    while let Some(chunk) = chunks.next().await {
        let chunk = chunk.map_err(|err| ApiError::bad_request(format!("The upload stopped: {err}")))?;
        written = written.saturating_add(u64::try_from(chunk.len()).unwrap_or(u64::MAX));
        if written > cap {
            return Err(too_large());
        }
        file.write_all(&chunk)
            .await
            .map_err(|err| ApiError::internal(format!("Could not store the file: {err}")))?;
    }
    file.flush()
        .await
        .map_err(|err| ApiError::internal(format!("Could not store the file: {err}")))?;
    Ok(written)
}

/// Copies `source` to `file`, refusing more than `cap` bytes ([`ATTACHMENT_MAX_BYTES`]); returns the size copied.
async fn write_copy(mut file: tokio::fs::File, source: impl AsyncRead + Unpin, cap: u64) -> Result<u64, ApiError> {
    let mut capped = source.take(cap.saturating_add(1));
    let copied = tokio::io::copy(&mut capped, &mut file)
        .await
        .map_err(|err| ApiError::internal(format!("Could not copy the file: {err}")))?;
    if copied > cap {
        return Err(too_large());
    }
    file.flush()
        .await
        .map_err(|err| ApiError::internal(format!("Could not copy the file: {err}")))?;
    Ok(copied)
}

/// Records a file just written to the draft's folder, after checking it really sits under the attachments root.
/// Deletes the file when it cannot be recorded.
async fn record_file(
    state: &AppState,
    draft_id: &str,
    path: &FsPath,
    name: &str,
    size: u64,
    mime: Option<&str>,
) -> Result<AttachmentRecord, ApiError> {
    let recorded = async {
        if state.launch_prompts.is_claimed(draft_id) {
            return Err(ApiError::conflict("This draft is starting; its attachments can no longer change."));
        }
        let root = attachments_root(&state.data_dir);
        let (Ok(root), Ok(real)) = (tokio::fs::canonicalize(&root).await, tokio::fs::canonicalize(path).await) else {
            return Err(ApiError::internal("Could not resolve the stored file"));
        };
        if !real.starts_with(&root) {
            return Err(ApiError::bad_request("The file landed outside the attachment folder"));
        }
        let id = ulid::Ulid::new().to_string();
        state
            .db
            .add_draft_attachment(NewAttachment { id: &id, draft_id, name, size, mime })
            .map_err(core_error)
    }
    .await;
    if recorded.is_err() {
        let _ = tokio::fs::remove_file(path).await;
    }
    recorded
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct UploadQuery {
    /// The file's own name; the stored name is a safe form of it.
    name: Option<String>,
}

/// The file's MIME type from `Content-Type`, unless it says nothing (`application/octet-stream`).
fn upload_mime(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::CONTENT_TYPE)?.to_str().ok()?.trim();
    let essence = value.split(';').next().unwrap_or(value).trim();
    (!essence.is_empty() && !essence.eq_ignore_ascii_case("application/octet-stream"))
        .then(|| essence.to_ascii_lowercase())
}

/// `POST /api/drafts/{id}/attachments?name=<file name>`: the body is the file's bytes.
pub(crate) async fn upload_attachment(
    State(state): State<Arc<AppState>>,
    Path(draft_id): Path<String>,
    Query(query): Query<UploadQuery>,
    headers: HeaderMap,
    body: Body,
) -> Result<(StatusCode, Json<AttachmentRecord>), ApiError> {
    let draft = editable_draft(&state, &draft_id)?;
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    if let Some(problem) = attachment_limit_problem(&draft.attachments, declared) {
        return Err(if declared > ATTACHMENT_MAX_BYTES { too_large() } else { ApiError::bad_request(problem) });
    }
    let mime = upload_mime(&headers);
    let name = sanitize_attachment_name(query.name.as_deref().unwrap_or(""), mime.as_deref());
    let dir = draft_folder(&state, &draft_id).await?;
    let (path, stored, file) = create_unique_file(&dir, &name, &draft.attachments).await?;
    let size = match write_upload(file, body.into_data_stream(), ATTACHMENT_MAX_BYTES).await {
        Ok(size) => size,
        Err(err) => {
            let _ = tokio::fs::remove_file(&path).await;
            return Err(err);
        }
    };
    let attachment = record_file(&state, &draft_id, &path, &stored, size, mime.as_deref()).await?;
    broadcast_draft(&state, &draft_id);
    Ok((StatusCode::CREATED, Json(attachment)))
}

#[derive(Debug, Deserialize)]
pub(crate) struct FromPathsReq {
    paths: Vec<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct RefusedPath {
    path: String,
    reason: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct FromPathsResp {
    added: Vec<AttachmentRecord>,
    refused: Vec<RefusedPath>,
}

/// Copies one dropped file into the draft's folder, or says why it cannot.
async fn copy_path(
    state: &AppState,
    draft_id: &str,
    dir: &FsPath,
    raw: &str,
    existing: &[AttachmentRecord],
) -> Result<AttachmentRecord, String> {
    let source = PathBuf::from(raw);
    if !source.is_absolute() {
        return Err("Not an absolute path".to_string());
    }
    let meta = tokio::fs::metadata(&source).await.map_err(|_| "Not found".to_string())?;
    if meta.is_dir() {
        return Err("Folders cannot be attached yet".to_string());
    }
    if !meta.is_file() {
        return Err("Not a regular file".to_string());
    }
    if let Some(problem) = attachment_limit_problem(existing, meta.len()) {
        return Err(problem);
    }
    let file_name = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mime = mime_guess::from_path(&source).first().map(|m| m.essence_str().to_string());
    let name = sanitize_attachment_name(&file_name, mime.as_deref());
    let reader = tokio::fs::File::open(&source)
        .await
        .map_err(|err| format!("Could not read the file: {err}"))?;
    let (path, stored, file) = create_unique_file(dir, &name, existing).await.map_err(|e| e.message().to_string())?;
    let size = match write_copy(file, reader, ATTACHMENT_MAX_BYTES).await {
        Ok(size) => size,
        Err(err) => {
            let _ = tokio::fs::remove_file(&path).await;
            return Err(err.message().to_string());
        }
    };
    record_file(state, draft_id, &path, &stored, size, mime.as_deref())
        .await
        .map_err(|e| e.message().to_string())
}

/// `POST /api/drafts/{id}/attachments/from-paths`: copies files dropped on the desktop app, which hands over paths
/// rather than file contents. Regular files only; each one refused is named with its reason.
pub(crate) async fn attach_from_paths(
    State(state): State<Arc<AppState>>,
    Path(draft_id): Path<String>,
    Json(req): Json<FromPathsReq>,
) -> Result<(StatusCode, Json<FromPathsResp>), ApiError> {
    let draft = editable_draft(&state, &draft_id)?;
    if req.paths.is_empty() {
        return Err(ApiError::bad_request("No files to attach"));
    }
    if req.paths.len() > DRAFT_ATTACHMENTS_MAX_COUNT {
        return Err(ApiError::bad_request(format!(
            "A draft holds at most {DRAFT_ATTACHMENTS_MAX_COUNT} files"
        )));
    }
    let dir = draft_folder(&state, &draft_id).await?;
    let mut existing = draft.attachments;
    let mut added = Vec::new();
    let mut refused = Vec::new();
    for raw in req.paths {
        match copy_path(&state, &draft_id, &dir, &raw, &existing).await {
            Ok(attachment) => {
                existing.push(attachment.clone());
                added.push(attachment);
            }
            Err(reason) => refused.push(RefusedPath { path: raw, reason }),
        }
    }
    if !added.is_empty() {
        broadcast_draft(&state, &draft_id);
    }
    let status = if added.is_empty() { StatusCode::OK } else { StatusCode::CREATED };
    Ok((status, Json(FromPathsResp { added, refused })))
}

/// `DELETE /api/drafts/{id}/attachments/{attachment_id}`.
pub(crate) async fn delete_attachment(
    State(state): State<Arc<AppState>>,
    Path((draft_id, attachment_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    editable_draft(&state, &draft_id)?;
    let removed = state
        .db
        .delete_draft_attachment(&draft_id, &attachment_id)
        .map_err(core_error)?
        .ok_or_else(|| ApiError::not_found(format!("Attachment {attachment_id} not found")))?;
    if let Some(dir) = folder_path(&state, &draft_id) {
        match tokio::fs::remove_file(dir.join(&removed.name)).await {
            Ok(()) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => warn!(draft_id, error = %err, "could not delete an attachment file"),
        }
    }
    broadcast_draft(&state, &draft_id);
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drafts::LaunchPlan;
    use axum::response::IntoResponse;
    use eliv_core::NewDraft;
    use eliv_core::config::ElivConfig;
    use eliv_core::db::{Db, NewSession};
    use eliv_core::git::GitSnapshot;
    use eliv_core::types::{HarnessKind, SessionKind, SessionStatus, TitleSource};
    use eliv_providers::provider_for;
    use eliv_pty::PtyManager;
    use std::time::Duration;

    /// A daemon state over a fresh data dir, with starter profiles, project `p1` and draft `d1`.
    fn setup() -> Arc<AppState> {
        setup_in(&format!("eliv-attach-test-{}", ulid::Ulid::new()))
    }

    fn setup_in(folder: &str) -> Arc<AppState> {
        let base = std::env::temp_dir().join(folder);
        let db = Db::open_in_memory().expect("db");
        for (name, harness) in [("claude", HarnessKind::Claude), ("pi", HarnessKind::Pi), ("shell", HarnessKind::Shell)] {
            db.create_profile(name, &eliv_core::config::ProfileConfig::starter_for(harness))
                .expect("profile");
        }
        db.upsert_project("p1", "proj", "/tmp/eliv-attach-proj", None).expect("project");
        add_draft(&db, "d1");
        Arc::new(AppState::new(
            ElivConfig::default(),
            base.join("config.toml"),
            base,
            None,
            db,
            PtyManager::new(1024),
            "http://127.0.0.1:7420".to_string(),
        ))
    }

    fn add_draft(db: &Db, id: &str) {
        db.create_draft(NewDraft {
            id,
            project_id: "p1",
            profile_name: "claude",
            model: None,
            effort: None,
            cwd: None,
            body: "look",
            editor_state: None,
        })
        .expect("draft");
    }

    fn status_of<T>(result: Result<T, ApiError>) -> StatusCode {
        match result {
            Ok(_) => StatusCode::OK,
            Err(err) => err.into_response().status(),
        }
    }

    async fn upload(state: &Arc<AppState>, draft: &str, name: &str, bytes: &[u8]) -> Result<AttachmentRecord, ApiError> {
        let mut headers = HeaderMap::new();
        headers.insert(header::CONTENT_TYPE, "image/png".parse().expect("header"));
        let query = UploadQuery { name: Some(name.to_string()) };
        let body = Body::from(bytes.to_vec());
        upload_attachment(State(Arc::clone(state)), Path(draft.to_string()), Query(query), headers, body)
            .await
            .map(|(_, Json(record))| record)
    }

    fn folder(state: &AppState, id: &str) -> PathBuf {
        folder_path(state, id).expect("plain id")
    }

    /// Waits for a background deletion to finish.
    async fn gone(path: &FsPath) -> bool {
        for _ in 0..100 {
            if !path.exists() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        false
    }

    fn start_session(state: &AppState, id: &str, attachments_id: &str) {
        state
            .db
            .create_session(NewSession {
                id,
                project_id: "p1",
                profile_name: "claude",
                harness: HarnessKind::Claude,
                kind: SessionKind::Interactive,
                parent_session_id: None,
                title: "t",
                title_source: TitleSource::Auto,
                status: SessionStatus::Idle,
                cwd: "/tmp/eliv-attach-proj",
                native_session_id: None,
                transcript_path: None,
                git: GitSnapshot::default(),
                created_at: None,
                last_activity_at: None,
            })
            .expect("session");
        state.db.set_session_attachments_id(id, Some(attachments_id)).expect("attachments id");
    }

    #[tokio::test]
    async fn an_upload_lands_in_the_draft_folder_under_a_safe_unique_name() {
        let state = setup();
        let mut events = state.events_tx.subscribe();
        let first = upload(&state, "d1", r"C:\shots\screen shot.png", b"png-1").await.expect("first");
        let second = upload(&state, "d1", "Screen Shot.png", b"png-22").await.expect("second");
        assert_eq!(first.name, "screen shot.png");
        assert_eq!(second.name, "Screen Shot (2).png");
        assert_eq!(second.size, 6);
        assert_eq!(second.mime.as_deref(), Some("image/png"));
        assert_eq!(std::fs::read(folder(&state, "d1").join("screen shot.png")).expect("file"), b"png-1");

        match events.recv().await.expect("event") {
            ServerEvent::DraftUpsert { draft } => assert_eq!(draft.attachments.len(), 1),
            other => panic!("expected a draft upsert, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&state.data_dir);
    }

    #[tokio::test]
    async fn a_missing_draft_a_starting_draft_and_an_oversized_declaration_are_refused() {
        let state = setup();
        assert_eq!(status_of(upload(&state, "gone", "a.txt", b"x").await), StatusCode::NOT_FOUND);

        let plan = LaunchPlan::settle(&state, provider_for(HarnessKind::Claude), "Claude", Some("hi"), Some("d1"))
            .expect("plan");
        assert_eq!(status_of(upload(&state, "d1", "a.txt", b"x").await), StatusCode::CONFLICT);
        drop(plan);
        assert!(upload(&state, "d1", "a.txt", b"x").await.is_ok(), "the claim ends with the plan");

        let mut headers = HeaderMap::new();
        headers.insert(header::CONTENT_LENGTH, (ATTACHMENT_MAX_BYTES + 1).to_string().parse().expect("header"));
        let result = upload_attachment(
            State(Arc::clone(&state)),
            Path("d1".to_string()),
            Query(UploadQuery::default()),
            headers,
            Body::empty(),
        )
        .await;
        assert_eq!(status_of(result), StatusCode::PAYLOAD_TOO_LARGE);
        let _ = std::fs::remove_dir_all(&state.data_dir);
    }

    #[tokio::test]
    async fn a_body_or_a_copy_past_the_cap_is_refused() {
        let dir = std::env::temp_dir().join(format!("eliv-attach-cap-{}", ulid::Ulid::new()));
        std::fs::create_dir_all(&dir).expect("dir");
        let file = tokio::fs::File::create(dir.join("a")).await.expect("file");
        let chunks = futures_util::stream::iter([
            Ok::<_, std::io::Error>(bytes::Bytes::from_static(b"12345")),
            Ok(bytes::Bytes::from_static(b"678")),
        ]);
        assert_eq!(status_of(write_upload(file, chunks, 6).await), StatusCode::PAYLOAD_TOO_LARGE);

        let file = tokio::fs::File::create(dir.join("b")).await.expect("file");
        assert_eq!(write_copy(file, &b"123456"[..], 6).await.expect("fits"), 6);
        let file = tokio::fs::File::create(dir.join("c")).await.expect("file");
        assert_eq!(status_of(write_copy(file, &b"1234567"[..], 6).await), StatusCode::PAYLOAD_TOO_LARGE);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn dropped_paths_copy_files_and_name_what_they_refuse() {
        let state = setup();
        let outside = state.data_dir.join("outside");
        std::fs::create_dir_all(outside.join("a folder")).expect("dirs");
        std::fs::write(outside.join("error.log"), b"boom").expect("file");
        let paths = vec![
            outside.join("error.log").to_string_lossy().into_owned(),
            outside.join("a folder").to_string_lossy().into_owned(),
            outside.join("missing.txt").to_string_lossy().into_owned(),
            "relative.txt".to_string(),
        ];
        let (status, Json(resp)) =
            attach_from_paths(State(Arc::clone(&state)), Path("d1".to_string()), Json(FromPathsReq { paths }))
                .await
                .expect("response");
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(resp.added.len(), 1);
        assert_eq!(resp.added[0].name, "error.log");
        assert_eq!(std::fs::read(folder(&state, "d1").join("error.log")).expect("copy"), b"boom");
        let reasons: Vec<&str> = resp.refused.iter().map(|r| r.reason.as_str()).collect();
        assert_eq!(reasons, ["Folders cannot be attached yet", "Not found", "Not an absolute path"]);
        let _ = std::fs::remove_dir_all(&state.data_dir);
    }

    #[tokio::test]
    async fn removing_an_attachment_deletes_its_row_and_its_file() {
        let state = setup();
        let added = upload(&state, "d1", "notes.txt", b"n").await.expect("upload");
        let path = folder(&state, "d1").join("notes.txt");
        assert!(path.is_file());
        let removed =
            delete_attachment(State(Arc::clone(&state)), Path(("d1".to_string(), added.id.clone()))).await;
        assert_eq!(removed.expect("delete"), StatusCode::NO_CONTENT);
        assert!(!path.exists());
        assert!(state.db.list_draft_attachments("d1").expect("list").is_empty());
        let again = delete_attachment(State(Arc::clone(&state)), Path(("d1".to_string(), added.id))).await;
        assert_eq!(status_of(again), StatusCode::NOT_FOUND);
        let _ = std::fs::remove_dir_all(&state.data_dir);
    }

    #[tokio::test]
    async fn sending_adds_the_block_of_absolute_paths_and_the_folder() {
        let state = setup();
        upload(&state, "d1", "shot.png", b"p").await.expect("upload");
        upload(&state, "d1", "error.log", b"e").await.expect("upload");
        let dir = folder(&state, "d1");
        assert!(dir.is_absolute());

        let plan = LaunchPlan::settle(&state, provider_for(HarnessKind::Claude), "Claude", Some(" Fix it "), Some("d1"))
            .expect("plan");
        let expected = format!(
            "Fix it\n\n<attachments>\n{}\n{}\n</attachments>",
            display_path(&dir.join("shot.png")),
            display_path(&dir.join("error.log"))
        );
        assert_eq!(plan.prompt.as_deref(), Some(expected.as_str()));
        assert_eq!(plan.attachment_dir.as_deref(), Some(dir.as_path()));
        assert_eq!(plan.attachments_id.as_deref(), Some("d1"));
        drop(plan);

        let blank = LaunchPlan::settle(&state, provider_for(HarnessKind::Pi), "Pi", None, Some("d1")).expect("plan");
        assert!(blank.prompt.as_deref().is_some_and(|p| p.starts_with("<attachments>\n")));
        drop(blank);

        let shell = LaunchPlan::settle(&state, provider_for(HarnessKind::Shell), "Shell", None, Some("d1"));
        assert_eq!(status_of(shell), StatusCode::BAD_REQUEST);

        add_draft(&state.db, "d2");
        let plain = LaunchPlan::settle(&state, provider_for(HarnessKind::Claude), "Claude", Some("hi"), Some("d2"))
            .expect("plan");
        assert_eq!(plain.prompt.as_deref(), Some("hi"));
        assert!(plain.attachment_dir.is_none() && plain.attachments_id.is_none());
        let _ = std::fs::remove_dir_all(&state.data_dir);
    }

    #[test]
    fn a_verbatim_prefix_is_dropped_from_a_path_the_harness_reads() {
        assert_eq!(display_path(FsPath::new(r"\\?\C:\data\a.png")), r"C:\data\a.png");
        assert_eq!(display_path(FsPath::new(r"\\?\UNC\server\share\a.png")), r"\\server\share\a.png");
        assert_eq!(display_path(FsPath::new("/data/a.png")), "/data/a.png");
    }

    #[tokio::test]
    async fn a_folder_goes_when_its_draft_is_discarded_or_its_session_settles() {
        let state = setup();
        upload(&state, "d1", "a.txt", b"a").await.expect("upload");
        let dir = folder(&state, "d1");
        crate::drafts::delete_draft(State(Arc::clone(&state)), Path("d1".to_string())).await.expect("discard");
        assert!(gone(&dir).await, "a discarded draft's folder is deleted");

        add_draft(&state.db, "d2");
        upload(&state, "d2", "b.txt", b"b").await.expect("upload");
        let dir = folder(&state, "d2");
        start_session(&state, "d2", "d2");
        state.db.delete_draft("d2").expect("sent");
        release_folder(&state, "d2");
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(dir.is_dir(), "an unsettled session still reads it");
        assert_eq!(resume_folder(&state, "d2", "claude").as_deref(), Some(dir.as_path()));

        let settings = ClaudeProvider::attachment_settings_path(&state.data_dir, "d2");
        std::fs::create_dir_all(settings.parent().expect("parent")).expect("settings dir");
        std::fs::write(&settings, "{}").expect("settings");
        state.db.set_session_settled("d2", true).expect("settle");
        release_session_folder(&state, "d2");
        assert!(gone(&dir).await, "a settled session's folder is deleted");
        assert!(gone(&settings).await, "and the Claude settings that list it");
        assert_eq!(resume_folder(&state, "d2", "claude"), None);
        let _ = std::fs::remove_dir_all(&state.data_dir);
    }

    #[tokio::test]
    async fn a_resume_through_a_batch_file_leaves_out_a_folder_cmd_would_misread() {
        let state = setup_in(&format!("eliv-attach-R&D-{}", ulid::Ulid::new()));
        upload(&state, "d1", "a.txt", b"a").await.expect("upload");
        start_session(&state, "s1", "d1");
        let dir = folder(&state, "d1");
        assert_eq!(resume_folder(&state, "s1", r"Z:\missing\claude.exe").as_deref(), Some(dir.as_path()));
        assert_eq!(resume_folder(&state, "s1", r"Z:\missing\claude.cmd"), None);
        let _ = std::fs::remove_dir_all(&state.data_dir);
    }

    #[tokio::test]
    async fn the_startup_sweep_keeps_only_folders_something_reads() {
        let state = setup();
        upload(&state, "d1", "kept.txt", b"k").await.expect("upload");
        let root = attachments_root(&state.data_dir);
        std::fs::create_dir_all(root.join("orphan")).expect("orphan");
        std::fs::write(root.join("stray.txt"), b"s").expect("stray file");
        let orphan_settings = ClaudeProvider::attachment_settings_path(&state.data_dir, "orphan");
        let kept_settings = ClaudeProvider::attachment_settings_path(&state.data_dir, "d1");
        std::fs::create_dir_all(orphan_settings.parent().expect("parent")).expect("settings dir");
        std::fs::write(&orphan_settings, "{}").expect("orphan settings");
        std::fs::write(&kept_settings, "{}").expect("kept settings");
        spawn_startup_sweep(&state);
        assert!(gone(&root.join("orphan")).await);
        assert!(gone(&orphan_settings).await);
        assert!(kept_settings.is_file(), "a draft still reads d1");
        assert!(root.join("d1").join("kept.txt").is_file());
        assert!(root.join("stray.txt").is_file(), "only folders are swept");
        let _ = std::fs::remove_dir_all(&state.data_dir);
    }

    #[tokio::test]
    async fn the_startup_sweep_still_cleans_orphan_settings_without_an_attachments_root() {
        let state = setup();
        let orphan_settings = ClaudeProvider::attachment_settings_path(&state.data_dir, "orphan");
        std::fs::create_dir_all(orphan_settings.parent().expect("parent")).expect("settings dir");
        std::fs::write(&orphan_settings, "{}").expect("orphan settings");
        assert!(!attachments_root(&state.data_dir).exists());
        spawn_startup_sweep(&state);
        assert!(gone(&orphan_settings).await);
        let _ = std::fs::remove_dir_all(&state.data_dir);
    }

    #[tokio::test]
    async fn a_claimed_draft_cannot_record_a_late_file_or_be_discarded() {
        let state = setup();
        let dir = draft_folder(&state, "d1").await.expect("dir");
        let path = dir.join("late.txt");
        std::fs::write(&path, b"late").expect("write");

        let plan = LaunchPlan::settle(&state, provider_for(HarnessKind::Pi), "Pi", Some("hi"), Some("d1"))
            .expect("plan");
        let rec = record_file(&state, "d1", &path, "late.txt", 4, Some("text/plain")).await;
        assert_eq!(status_of(rec), StatusCode::CONFLICT);
        assert!(!path.exists(), "a refused file is removed from disk");
        let del = crate::drafts::delete_draft(State(Arc::clone(&state)), Path("d1".to_string())).await;
        assert_eq!(status_of(del), StatusCode::CONFLICT);
        drop(plan);
        let _ = std::fs::remove_dir_all(&state.data_dir);
    }

    #[tokio::test]
    async fn concurrent_case_colliding_uploads_get_distinct_names() {
        let state = setup();
        let (a, b) = tokio::join!(
            upload(&state, "d1", "Shot.png", b"first"),
            upload(&state, "d1", "shot.png", b"second"),
        );
        let first = a.expect("first upload");
        let second = b.expect("second upload");
        assert_ne!(first.name.to_lowercase(), second.name.to_lowercase());
        assert_eq!(state.db.list_draft_attachments("d1").expect("list").len(), 2);
        let _ = std::fs::remove_dir_all(&state.data_dir);
    }
}
