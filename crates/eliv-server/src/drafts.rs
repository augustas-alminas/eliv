//! Session drafts over HTTP, and the first prompt a draft's session starts with (`docs/architecture.md` "Session
//! Drafts"). A draft is a row of its own until it is sent; `POST /api/sessions` then starts the session under the
//! draft's ID and removes the draft.

use crate::routes::ApiError;
use crate::state::AppState;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use eliv_core::attachments::prompt_with_attachments;
use eliv_core::drafts::{clean_optional, launch_prompt_problem};
use eliv_core::types::ServerEvent;
use eliv_core::{CoreError, DraftPatch, DraftRecord, NewDraft};
use eliv_providers::{LaunchPromptDelivery, is_batch_shim};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex};

/// A first prompt the daemon holds for a harness whose extension pulls it (`LaunchPromptDelivery::Pull`).
struct PendingLaunchPrompt {
    text: String,
    /// The draft it came from, removed once the harness has the prompt: an unclaimed prompt is never lost.
    draft_id: Option<String>,
}

#[derive(Default)]
struct LaunchPromptState {
    pending: HashMap<String, PendingLaunchPrompt>,
    /// Draft IDs mid-spawn or awaiting a pulled prompt: a second send gets `409 Conflict` instead of double-spawning.
    claimed_drafts: HashSet<String>,
}

/// First prompts waiting to be pulled, by session ID, plus in-flight draft claims.
#[derive(Default)]
pub struct LaunchPrompts {
    inner: Mutex<LaunchPromptState>,
}

impl LaunchPrompts {
    fn lock(&self) -> std::sync::MutexGuard<'_, LaunchPromptState> {
        self.inner.lock().expect("launch prompts mutex poisoned")
    }

    fn claim_draft(&self, draft_id: &str) -> bool {
        self.lock().claimed_drafts.insert(draft_id.to_string())
    }

    fn release_draft(&self, draft_id: &str) {
        self.lock().claimed_drafts.remove(draft_id);
    }

    /// Whether the draft is starting a session right now (or waiting for its pulled prompt to be collected).
    pub(crate) fn is_claimed(&self, draft_id: &str) -> bool {
        self.lock().claimed_drafts.contains(draft_id)
    }

    fn hold(&self, session_id: &str, text: String, draft_id: Option<String>) {
        self.lock()
            .pending
            .insert(session_id.to_string(), PendingLaunchPrompt { text, draft_id });
    }

    fn take(&self, session_id: &str) -> Option<PendingLaunchPrompt> {
        let mut guard = self.lock();
        let pending = guard.pending.remove(session_id)?;
        if let Some(draft_id) = &pending.draft_id {
            guard.claimed_drafts.remove(draft_id);
        }
        Some(pending)
    }

    /// Drops a prompt nobody will pull any more (the terminal is gone) and returns its surviving `draft_id`, if any.
    pub fn forget(&self, session_id: &str) -> Option<String> {
        self.take(session_id).and_then(|pending| pending.draft_id)
    }
}

/// Called when a session's PTY exits: drops any uncollected launch prompt, releases its draft claim, and re-broadcasts
/// the surviving draft so clients that hid it optimistically restore it in the rail.
pub(crate) fn on_session_exited(state: &AppState, session_id: &str) {
    if let Some(draft_id) = state.launch_prompts.forget(session_id)
        && let Ok(Some(draft)) = state.db.get_draft(&draft_id)
    {
        state.broadcast(ServerEvent::DraftUpsert { draft });
    }
}

/// RAII claim on a draft ID while a session is starting; releases automatically on any early error path unless
/// transferred into `LaunchPrompts::pending` for a `Pull` delivery.
struct DraftClaim {
    prompts: Arc<LaunchPrompts>,
    draft_id: Option<String>,
}

impl DraftClaim {
    fn transfer(&mut self) -> Option<String> {
        self.draft_id.take()
    }
}

impl Drop for DraftClaim {
    fn drop(&mut self) {
        if let Some(id) = self.draft_id.take() {
            self.prompts.release_draft(&id);
        }
    }
}

fn core_error(err: CoreError) -> ApiError {
    match err {
        CoreError::InvalidInput(msg) => ApiError::bad_request(msg),
        CoreError::NotFound(msg) => ApiError::not_found(msg),
        other => ApiError::internal(other.to_string()),
    }
}

fn require_project(state: &AppState, project_id: &str) -> Result<(), ApiError> {
    let found = state
        .db
        .get_project(project_id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .is_some_and(|p| !p.archived);
    if found {
        Ok(())
    } else {
        Err(ApiError::not_found(format!("Project {project_id} not found")))
    }
}

fn require_profile(state: &AppState, profile: &str) -> Result<(), ApiError> {
    if state.has_profile(profile) {
        Ok(())
    } else {
        Err(ApiError::bad_request(format!("Unknown profile: {profile}")))
    }
}

pub(crate) async fn list_drafts(State(state): State<Arc<AppState>>) -> Result<Json<Vec<DraftRecord>>, ApiError> {
    state.db.list_drafts().map(Json).map_err(core_error)
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreateDraftReq {
    project_id: String,
    profile: String,
    model: Option<String>,
    effort: Option<String>,
    cwd: Option<String>,
    #[serde(default)]
    body: String,
    editor_state: Option<String>,
}

pub(crate) async fn create_draft(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateDraftReq>,
) -> Result<(StatusCode, Json<DraftRecord>), ApiError> {
    require_project(&state, &req.project_id)?;
    require_profile(&state, &req.profile)?;
    let id = ulid::Ulid::new().to_string();
    let draft = state
        .db
        .create_draft(NewDraft {
            id: &id,
            project_id: &req.project_id,
            profile_name: &req.profile,
            model: clean_optional(req.model.as_deref()).as_deref(),
            effort: clean_optional(req.effort.as_deref()).as_deref(),
            cwd: clean_optional(req.cwd.as_deref()).as_deref(),
            body: &req.body,
            editor_state: req.editor_state.as_deref(),
        })
        .map_err(core_error)?;
    state.broadcast(ServerEvent::DraftUpsert { draft: draft.clone() });
    Ok((StatusCode::CREATED, Json(draft)))
}

pub(crate) async fn update_draft(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(patch): Json<DraftPatch>,
) -> Result<Json<DraftRecord>, ApiError> {
    if let Some(project_id) = &patch.project_id {
        require_project(&state, project_id)?;
    }
    if let Some(profile) = &patch.profile_name {
        require_profile(&state, profile)?;
    }
    let draft = state
        .db
        .update_draft(&id, &patch)
        .map_err(core_error)?
        .ok_or_else(|| ApiError::not_found(format!("Draft {id} not found")))?;
    state.broadcast(ServerEvent::DraftUpsert { draft: draft.clone() });
    Ok(Json(draft))
}

pub(crate) async fn delete_draft(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    if state.launch_prompts.is_claimed(&id) {
        return Err(ApiError::conflict("This draft is already starting."));
    }
    if !state.db.delete_draft(&id).map_err(core_error)? {
        return Err(ApiError::not_found(format!("Draft {id} not found")));
    }
    crate::attachments::release_folder(&state, &id);
    state.broadcast(ServerEvent::DraftRemoved { draft_id: id, session_id: None });
    Ok(StatusCode::NO_CONTENT)
}

/// Removes an archived project's drafts, and their attachment folders, and tells every client.
pub(crate) fn remove_project_drafts(state: &AppState, project_id: &str) {
    for draft_id in state.db.delete_project_drafts(project_id).unwrap_or_default() {
        crate::attachments::release_folder(state, &draft_id);
        state.broadcast(ServerEvent::DraftRemoved { draft_id, session_id: None });
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct LaunchPromptResp {
    text: Option<String>,
}

/// `POST /api/sessions/{id}/launch-prompt`: a provider's extension collects its session's first prompt, once. The
/// draft the prompt came from is removed only now, when the harness has it.
pub(crate) async fn take_launch_prompt(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Json<LaunchPromptResp> {
    let Some(pending) = state.launch_prompts.take(&id) else {
        return Json(LaunchPromptResp { text: None });
    };
    if let Some(draft_id) = pending.draft_id {
        consume_draft(&state, &draft_id, &id);
    }
    Json(LaunchPromptResp { text: Some(pending.text) })
}

fn consume_draft(state: &AppState, draft_id: &str, session_id: &str) {
    if state.db.delete_draft(draft_id).unwrap_or(false) {
        state.broadcast(ServerEvent::DraftRemoved {
            draft_id: draft_id.to_string(),
            session_id: Some(session_id.to_string()),
        });
    }
}

/// What `POST /api/sessions` settled about a first prompt and a draft before it starts anything.
pub(crate) struct LaunchPlan {
    /// The session's ID: the draft's own when it is free, so the rail entry carries over.
    pub session_id: String,
    /// The first prompt, when the session starts with one; it ends with the draft's `<attachments>` block, if any.
    pub prompt: Option<String>,
    /// The folder of the draft's attached files (passed through Claude's settings or `agy`'s `--add-dir`).
    pub attachment_dir: Option<PathBuf>,
    /// The draft ID that names that folder, stored on the session so a resume and the cleanup can find it.
    pub attachments_id: Option<String>,
    delivery: LaunchPromptDelivery,
    draft_id: Option<String>,
    claim: Option<DraftClaim>,
    held_pull: bool,
}

impl LaunchPlan {
    /// Reads the request's `prompt` and `draft_id`, and adds the draft's attachments to the prompt. A prompt the
    /// harness cannot take, or one too long to start with, is refused here, before a session row exists; so is a
    /// draft already starting or gone.
    pub(crate) fn settle(
        state: &AppState,
        provider: &dyn eliv_providers::HarnessProvider,
        profile_label: &str,
        prompt: Option<&str>,
        draft_id: Option<&str>,
    ) -> Result<Self, ApiError> {
        let text = prompt.map(str::trim).filter(|p| !p.is_empty());
        let delivery = provider.launch_prompt_delivery();
        let draft_id = draft_id.map(str::trim).filter(|d| !d.is_empty());
        let (claim, draft) = if let Some(id) = draft_id {
            if !state.launch_prompts.claim_draft(id) {
                return Err(ApiError::conflict("This draft is already starting."));
            }
            let guard = DraftClaim {
                prompts: Arc::clone(&state.launch_prompts),
                draft_id: Some(id.to_string()),
            };
            let Some(draft) = state.db.get_draft(id).map_err(core_error)? else {
                return Err(ApiError::conflict("This draft was already sent or discarded."));
            };
            (Some(guard), Some(draft))
        } else {
            (None, None)
        };
        let (prompt, attachment_dir) = match draft.filter(|d| !d.attachments.is_empty()) {
            None => (text.map(str::to_string), None),
            Some(draft) => {
                if delivery == LaunchPromptDelivery::Unsupported {
                    return Err(ApiError::bad_request(format!(
                        "{profile_label} takes no attachments. Remove them, or pick another profile."
                    )));
                }
                let folder = crate::attachments::folder_path(state, &draft.id)
                    .ok_or_else(|| ApiError::bad_request("This draft's files cannot be found"))?;
                let paths: Vec<String> = draft
                    .attachments
                    .iter()
                    .map(|a| crate::attachments::display_path(&folder.join(&a.name)))
                    .collect();
                (prompt_with_attachments(text, &paths), Some(folder))
            }
        };
        if let Some(text) = &prompt {
            if delivery == LaunchPromptDelivery::Unsupported {
                return Err(ApiError::bad_request(format!(
                    "{profile_label} takes no prompt. Clear the text, or pick another profile."
                )));
            }
            if let Some(problem) = launch_prompt_problem(text) {
                return Err(ApiError::bad_request(problem));
            }
        }
        // A draft whose ID a session already holds (its prompt was never collected) starts under a new one.
        let session_id = match draft_id {
            Some(id) if state.db.get_session(id).map_err(core_error)?.is_none() => id.to_string(),
            _ => ulid::Ulid::new().to_string(),
        };
        let attachments_id = attachment_dir.as_ref().and(draft_id).map(str::to_string);
        Ok(Self {
            session_id,
            prompt,
            attachment_dir,
            attachments_id,
            delivery,
            draft_id: draft_id.map(str::to_string),
            claim,
            held_pull: false,
        })
    }

    /// Refuses a prompt that would reach a batch shim as an argument (`eliv_providers::is_batch_shim`).
    pub(crate) fn check_program(&self, program: &FsPath, profile_label: &str) -> Result<(), ApiError> {
        if self.prompt.is_some() && self.delivery == LaunchPromptDelivery::Argument && is_batch_shim(program) {
            return Err(ApiError::bad_request(format!(
                "{profile_label} runs through a batch file ({}), which cannot take a prompt safely. Point the \
                 profile's `binary` at the program itself, or start without a prompt.",
                program.display()
            )));
        }
        Ok(())
    }

    /// Registers a pulled prompt before spawning the PTY so a fast extension pull or immediate PTY exit cannot race it.
    pub(crate) fn prepare_spawn(&mut self, state: &AppState) {
        if self.delivery == LaunchPromptDelivery::Pull
            && let Some(text) = self.prompt.clone()
        {
            let claimed_id = self.claim.as_mut().and_then(DraftClaim::transfer);
            let held_draft_id = claimed_id.or_else(|| self.draft_id.clone());
            state.launch_prompts.hold(&self.session_id, text, held_draft_id);
            self.held_pull = true;
        }
    }

    /// Rolls back `prepare_spawn` when spawning the PTY fails; leaves the draft intact so it can be sent again.
    pub(crate) fn abort_spawn(self, state: &AppState) {
        if self.held_pull {
            let _ = state.launch_prompts.forget(&self.session_id);
        }
        // Any remaining `DraftClaim` releases on drop.
    }

    /// The terminal is running. A prompt passed as an argument has arrived, so its draft goes now; a pulled prompt was
    /// already registered in `prepare_spawn` and removes its draft when collected.
    pub(crate) fn started(self, state: &AppState) {
        if !self.held_pull
            && let Some(draft_id) = &self.draft_id
        {
            consume_draft(state, draft_id, &self.session_id);
        }
        // Any remaining `DraftClaim` releases on drop.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::IntoResponse;
    use eliv_core::config::ElivConfig;
    use eliv_core::db::{Db, NewSession};
    use eliv_core::git::GitSnapshot;
    use eliv_core::types::{HarnessKind, SessionKind, SessionStatus, TitleSource};
    use eliv_providers::provider_for;
    use eliv_pty::PtyManager;

    /// Starter profiles (`claude`, `agy`, `pi`, `shell`) and one project, `p1`.
    fn setup() -> Arc<AppState> {
        let base = std::env::temp_dir().join(format!("eliv-draft-test-{}", ulid::Ulid::new()));
        let db = Db::open_in_memory().expect("db");
        for (name, harness) in [
            ("claude", HarnessKind::Claude),
            ("agy", HarnessKind::Agy),
            ("pi", HarnessKind::Pi),
            ("shell", HarnessKind::Shell),
        ] {
            db.create_profile(name, &eliv_core::config::ProfileConfig::starter_for(harness))
                .expect("profile");
        }
        db.upsert_project("p1", "proj", "/tmp/eliv-draft-proj", None).expect("project");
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

    fn draft_req(profile: &str, body: &str) -> Json<CreateDraftReq> {
        Json(CreateDraftReq {
            project_id: "p1".to_string(),
            profile: profile.to_string(),
            model: Some(" opus ".to_string()),
            effort: Some(String::new()),
            cwd: None,
            body: body.to_string(),
            editor_state: None,
        })
    }

    async fn new_draft(state: &Arc<AppState>, profile: &str, body: &str) -> DraftRecord {
        let (status, Json(draft)) = create_draft(State(Arc::clone(state)), draft_req(profile, body))
            .await
            .expect("draft");
        assert_eq!(status, StatusCode::CREATED);
        draft
    }

    fn status_of<T>(result: Result<T, ApiError>) -> StatusCode {
        match result {
            Ok(_) => StatusCode::OK,
            Err(err) => err.into_response().status(),
        }
    }

    fn settle(state: &AppState, harness: HarnessKind, prompt: Option<&str>, draft: Option<&str>) -> Result<LaunchPlan, ApiError> {
        LaunchPlan::settle(state, provider_for(harness), "Profile", prompt, draft)
    }

    #[tokio::test]
    async fn drafts_are_created_changed_and_discarded_over_http() {
        let state = setup();
        let mut events = state.events_tx.subscribe();
        let draft = new_draft(&state, "claude", "first words").await;
        assert_eq!(draft.model.as_deref(), Some("opus"));
        assert_eq!(draft.effort, None);
        assert!(matches!(events.try_recv(), Ok(ServerEvent::DraftUpsert { .. })));

        let patch: DraftPatch = serde_json::from_str(r#"{"body":"more words","profile":"pi"}"#).expect("patch");
        let Json(updated) = update_draft(State(Arc::clone(&state)), Path(draft.id.clone()), Json(patch))
            .await
            .expect("update");
        assert_eq!((updated.body.as_str(), updated.profile_name.as_str()), ("more words", "pi"));

        let Json(listed) = list_drafts(State(Arc::clone(&state))).await.expect("list");
        assert_eq!(listed.len(), 1);

        let unknown: DraftPatch = serde_json::from_str(r#"{"profile":"nope"}"#).expect("patch");
        let refused = update_draft(State(Arc::clone(&state)), Path(draft.id.clone()), Json(unknown)).await;
        assert_eq!(status_of(refused), StatusCode::BAD_REQUEST);
        let mut elsewhere = draft_req("claude", "x");
        elsewhere.0.project_id = "missing".to_string();
        assert_eq!(status_of(create_draft(State(Arc::clone(&state)), elsewhere).await), StatusCode::NOT_FOUND);

        let gone = delete_draft(State(Arc::clone(&state)), Path(draft.id.clone())).await.expect("delete");
        assert_eq!(gone, StatusCode::NO_CONTENT);
        let again = delete_draft(State(Arc::clone(&state)), Path(draft.id)).await;
        assert_eq!(status_of(again), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_prompt_is_refused_where_it_cannot_be_delivered() {
        let state = setup();
        assert_eq!(status_of(settle(&state, HarnessKind::Shell, Some("hello"), None)), StatusCode::BAD_REQUEST);
        // Blank text is no prompt at all, so a shell still opens.
        let bare = settle(&state, HarnessKind::Shell, Some("  \n"), None).expect("bare");
        assert_eq!(bare.prompt, None);

        let long = "x".repeat(eliv_core::drafts::LAUNCH_PROMPT_MAX_CHARS + 1);
        assert_eq!(status_of(settle(&state, HarnessKind::Claude, Some(&long), None)), StatusCode::BAD_REQUEST);

        // An argument to a batch shim goes through cmd.exe; a pulled prompt never touches the command line.
        let by_argument = settle(&state, HarnessKind::Claude, Some("a \"quote\" & more"), None).expect("plan");
        assert_eq!(status_of(by_argument.check_program(FsPath::new(r"C:\npm\claude.CMD"), "Claude")), StatusCode::BAD_REQUEST);
        assert!(by_argument.check_program(FsPath::new(r"C:\bin\claude.exe"), "Claude").is_ok());
        let pulled = settle(&state, HarnessKind::Pi, Some("a \"quote\" & more"), None).expect("plan");
        assert!(pulled.check_program(FsPath::new(r"C:\pi\pi.cmd"), "Pi").is_ok());
        let no_prompt = settle(&state, HarnessKind::Claude, None, None).expect("plan");
        assert!(no_prompt.check_program(FsPath::new(r"C:\npm\claude.cmd"), "Claude").is_ok());
    }

    #[tokio::test]
    async fn a_sent_draft_gives_the_session_its_id_and_goes_once_the_prompt_arrived() {
        let state = setup();
        let draft = new_draft(&state, "claude", "fix it").await;
        let mut events = state.events_tx.subscribe();

        let plan = settle(&state, HarnessKind::Claude, Some(" fix it \n"), Some(&draft.id)).expect("plan");
        assert_eq!(plan.session_id, draft.id);
        assert_eq!(plan.prompt.as_deref(), Some("fix it"));
        plan.started(&state);
        assert!(state.db.get_draft(&draft.id).expect("get").is_none());
        match events.try_recv() {
            Ok(ServerEvent::DraftRemoved { draft_id, session_id }) => {
                assert_eq!(draft_id, draft.id);
                assert_eq!(session_id.as_deref(), Some(draft.id.as_str()));
            }
            other => panic!("expected draft.removed, got {other:?}"),
        }

        // A second window sending the same draft starts nothing.
        assert_eq!(status_of(settle(&state, HarnessKind::Claude, Some("fix it"), Some(&draft.id))), StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn a_pulled_prompt_keeps_its_draft_until_the_harness_collects_it() {
        let state = setup();
        let draft = new_draft(&state, "pi", "fix it").await;

        let mut plan = settle(&state, HarnessKind::Pi, Some("fix it"), Some(&draft.id)).expect("plan");
        let session_id = plan.session_id.clone();
        // While starting or waiting for the extension pull, a second send of the same draft gets 409 Conflict.
        assert_eq!(
            status_of(settle(&state, HarnessKind::Pi, Some("fix it"), Some(&draft.id))),
            StatusCode::CONFLICT
        );
        plan.prepare_spawn(&state);
        plan.started(&state);
        assert!(state.db.get_draft(&draft.id).expect("get").is_some());
        assert_eq!(
            status_of(settle(&state, HarnessKind::Pi, Some("fix it"), Some(&draft.id))),
            StatusCode::CONFLICT
        );

        let Json(first) = take_launch_prompt(State(Arc::clone(&state)), Path(session_id.clone())).await;
        assert_eq!(first.text.as_deref(), Some("fix it"));
        assert!(state.db.get_draft(&draft.id).expect("get").is_none());
        let Json(second) = take_launch_prompt(State(Arc::clone(&state)), Path(session_id)).await;
        assert_eq!(second.text, None);
    }

    #[tokio::test]
    async fn aborted_spawn_and_early_exit_release_draft_claim_and_restore_draft() {
        let state = setup();
        let draft = new_draft(&state, "pi", "fix it").await;

        // Failed spawn releases the held prompt and claim so the draft can be sent again.
        let mut failed = settle(&state, HarnessKind::Pi, Some("fix it"), Some(&draft.id)).expect("plan");
        let failed_sid = failed.session_id.clone();
        failed.prepare_spawn(&state);
        failed.abort_spawn(&state);
        assert!(state.launch_prompts.take(&failed_sid).is_none());

        // Exited PTY before pull releases the claim and re-broadcasts `draft.upsert` so clients restore it.
        let mut events = state.events_tx.subscribe();
        let mut exited = settle(&state, HarnessKind::Pi, Some("fix it"), Some(&draft.id)).expect("plan");
        let exited_sid = exited.session_id.clone();
        exited.prepare_spawn(&state);
        exited.started(&state);
        on_session_exited(&state, &exited_sid);
        assert!(matches!(
            events.try_recv(),
            Ok(ServerEvent::DraftUpsert { draft: restored }) if restored.id == draft.id
        ));
        // Draft can now be sent again.
        let retried = settle(&state, HarnessKind::Pi, Some("fix it"), Some(&draft.id)).expect("retry");
        assert_eq!(retried.session_id, draft.id);
    }

    #[tokio::test]
    async fn a_draft_whose_id_a_session_holds_starts_under_a_new_one() {
        let state = setup();
        let draft = new_draft(&state, "pi", "fix it").await;
        state
            .db
            .create_session(NewSession {
                id: &draft.id,
                project_id: "p1",
                profile_name: "pi",
                harness: HarnessKind::Pi,
                kind: SessionKind::Interactive,
                parent_session_id: None,
                title: "earlier",
                title_source: TitleSource::Auto,
                status: SessionStatus::Idle,
                cwd: "/tmp/eliv-draft-proj",
                native_session_id: None,
                transcript_path: None,
                git: GitSnapshot::default(),
                created_at: None,
                last_activity_at: None,
            })
            .expect("session");
        let plan = settle(&state, HarnessKind::Pi, Some("fix it"), Some(&draft.id)).expect("plan");
        assert_ne!(plan.session_id, draft.id);
    }

    #[test]
    fn a_held_prompt_is_handed_over_once() {
        let prompts = LaunchPrompts::default();
        prompts.hold("s1", "hello".to_string(), Some("d1".to_string()));
        let first = prompts.take("s1").expect("held");
        assert_eq!(first.text, "hello");
        assert_eq!(first.draft_id.as_deref(), Some("d1"));
        assert!(prompts.take("s1").is_none());

        prompts.hold("s2", "bye".to_string(), None);
        prompts.forget("s2");
        assert!(prompts.take("s2").is_none());
    }
}
