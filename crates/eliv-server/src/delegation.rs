use crate::state::AppState;
use eliv_core::config::{expand_tilde, normalize_path};
use eliv_core::db::NewSession;
use eliv_core::git::GitSnapshot;
use eliv_core::types::{
    DelegationRunRecord, DelegationRunView, DelegationState, HarnessKind, ServerEvent, SessionKind,
    SessionRecord, SessionStatus, TitleSource, now_ms,
};
use eliv_delegate::{
    ExitOutcome, QueueMessageError, RunMachine, TurnEndOutcome, format_batched_followups,
    format_child_preamble, should_stop_idle_child, summarize_prompt_title,
};
use eliv_providers::{SessionContext, TurnHookEvent};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tracing::{debug, info, warn};

const RECENT_USER_INPUT_GUARD_MS: i64 = 5_000;
/// Upper bound on how often the idle-child sweeper runs.
const IDLE_SWEEP_MAX_INTERVAL_SECS: u64 = 60;

struct LiveRun {
    machine: RunMachine,
    profile_name: String,
    harness: HarnessKind,
    parent_title: String,
    depth: u32,
    ever_started_turn: bool,
    restarting_for_resume: bool,
    inbox_listeners: usize,
    last_user_input_ms: Option<i64>,
    wait_notify: Arc<Notify>,
    inbox_notify: Arc<Notify>,
}

struct QueuedLaunch {
    session_id: String,
    profile_name: String,
    prompt: String,
    model_override: Option<String>,
    effort_override: Option<String>,
    depth: u32,
}

#[derive(Default)]
struct CoordinatorInner {
    runs: HashMap<String, LiveRun>,
    queues: HashMap<String, VecDeque<QueuedLaunch>>,
}

#[derive(Default)]
pub struct DelegationCoordinator {
    inner: Mutex<CoordinatorInner>,
}

#[derive(Debug, Deserialize)]
pub struct CreateDelegationReq {
    pub profile: String,
    pub prompt: String,
    pub parent_session_id: Option<String>,
    pub cwd: Option<String>,
    pub title: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub parent_depth: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct SendMessageReq {
    pub body: String,
}

#[derive(Debug, Serialize)]
pub struct SendMessageResp {
    pub run_id: String,
    pub seq: i64,
    pub state: DelegationState,
    pub delivery: String,
}

#[derive(Debug, Serialize)]
pub struct InboxPollItem {
    pub seq: i64,
    pub text: String,
}

#[derive(Debug, Serialize)]
pub struct InboxPollResp {
    pub messages: Vec<InboxPollItem>,
}

#[derive(Debug)]
pub enum DelegationError {
    BadRequest(String),
    Forbidden(String),
    NotFound(String),
    Conflict(String),
    Internal(String),
}

struct ListenerGuard {
    state: Arc<AppState>,
    session_id: String,
}

impl Drop for ListenerGuard {
    fn drop(&mut self) {
        let mut guard = self
            .state
            .delegations
            .inner
            .lock()
            .expect("delegations mutex poisoned");
        if let Some(live) = guard.runs.get_mut(&self.session_id) {
            live.inbox_listeners = live.inbox_listeners.saturating_sub(1);
        }
    }
}

fn check_codex_target(state: &AppState, profile_name: &str) -> Result<(), DelegationError> {
    if state.profile_config(profile_name).is_some_and(|p| p.harness == HarnessKind::Codex && p.allows_delegation()) {
        Ok(())
    } else {
        Err(DelegationError::Forbidden("Codex delegation is disabled for this profile".into()))
    }
}

impl DelegationCoordinator {
    fn lock(&self) -> std::sync::MutexGuard<'_, CoordinatorInner> {
        self.inner.lock().expect("delegations mutex poisoned")
    }

    /// Starts the background sweeper that stops finished delegated children's idle terminals
    /// (`[delegation] idle_child_stop_secs`, `0` disables). Must run inside the Tokio runtime.
    pub fn spawn_idle_child_sweeper(&self, state: &Arc<AppState>) {
        let secs = state.config.delegation.idle_child_stop_secs;
        if secs == 0 {
            return;
        }
        let state = Arc::clone(state);
        let threshold_ms = i64::try_from(secs.saturating_mul(1000)).unwrap_or(i64::MAX);
        tokio::spawn(async move {
            let period = Duration::from_secs(secs.clamp(1, IDLE_SWEEP_MAX_INTERVAL_SECS));
            let mut tick = tokio::time::interval(period);
            loop {
                tick.tick().await;
                state.delegations.stop_idle_children(&state, threshold_ms, now_ms());
            }
        });
    }

    /// Stops the terminal of every finished delegated child idle for at least `threshold_ms`.
    /// The session row (status, error message) is left as is; `eliv runs send` restarts the
    /// child. Returns the stopped session IDs.
    pub fn stop_idle_children(&self, state: &Arc<AppState>, threshold_ms: i64, now: i64) -> Vec<String> {
        let idle = self.idle_children_to_stop(state, &state.pty.alive_ids(), threshold_ms, now);
        let mut stopped = Vec::with_capacity(idle.len());
        for (id, idle_ms) in idle {
            state.pty.kill(&id);
            info!(session_id = %id, idle_secs = idle_ms / 1000, "stopped idle delegated child terminal");
            if let Ok(Some(rec)) = state.db.get_session(&id) {
                state.broadcast(ServerEvent::SessionUpsert {
                    session: state.session_view(rec),
                });
            }
            stopped.push(id);
        }
        stopped
    }

    /// Finished delegated children with a live terminal (`alive`) whose last turn, typing, or run
    /// change is at least `threshold_ms` old, with how long each has been idle.
    pub fn idle_children_to_stop(
        &self,
        state: &Arc<AppState>,
        alive: &HashSet<String>,
        threshold_ms: i64,
        now: i64,
    ) -> Vec<(String, i64)> {
        let candidates: Vec<(String, DelegationState, i64)> = {
            let guard = self.lock();
            guard
                .runs
                .iter()
                .filter(|(id, live)| alive.contains(*id) && !live.restarting_for_resume)
                .map(|(id, live)| (id.clone(), live.machine.state, live.last_user_input_ms.unwrap_or(0)))
                .collect()
        };
        candidates
            .into_iter()
            .filter_map(|(id, run_state, last_input_ms)| {
                let session = state.db.get_session(&id).ok().flatten()?;
                let finished_ms = state
                    .db
                    .get_delegation_run(&id)
                    .ok()
                    .flatten()
                    .and_then(|run| run.finished_at)
                    .unwrap_or(0);
                let busy = matches!(
                    session.status,
                    SessionStatus::Working | SessionStatus::Waiting | SessionStatus::Starting
                );
                let last_event_ms = session.last_activity_at.max(finished_ms).max(last_input_ms);
                should_stop_idle_child(run_state, busy, last_event_ms, now, threshold_ms)
                    .then(|| (id, now.saturating_sub(last_event_ms)))
            })
            .collect()
    }

    pub fn is_restarting_for_resume(&self, session_id: &str) -> bool {
        let guard = self.lock();
        guard
            .runs
            .get(session_id)
            .is_some_and(|r| r.restarting_for_resume)
    }

    pub fn notify_inbox(&self, session_id: &str) {
        let notify = {
            let guard = self.lock();
            guard.runs.get(session_id).map(|r| Arc::clone(&r.inbox_notify))
        };
        if let Some(n) = notify {
            n.notify_waiters();
        }
    }

    /// Creates a delegated child session + run, queues or spawns it respecting per-profile limits.
    pub async fn create_delegation(
        &self,
        state: &Arc<AppState>,
        req: CreateDelegationReq,
    ) -> Result<DelegationRunView, DelegationError> {
        let prompt = req.prompt.trim().to_string();
        if prompt.is_empty() {
            return Err(DelegationError::BadRequest(
                "Delegation prompt cannot be empty".to_string(),
            ));
        }

        let profile = state
            .profile_config(&req.profile)
            .ok_or_else(|| DelegationError::BadRequest(format!("Unknown profile: {}", req.profile)))?;

        if !profile.harness_supports_delegation() {
            let reason = match profile.harness {
                HarnessKind::Agy => format!(
                    "Profile '{}' uses Antigravity (agy), which is currently disabled as a delegation target. Use an interactive agy session or delegate to a 'pi' / opted-in 'claude' or 'codex' profile.",
                    req.profile
                ),
                HarnessKind::Shell => {
                    format!("Profile '{}' is a plain shell and cannot be delegated to.", req.profile)
                }
                _ => format!("Profile '{}' does not support delegation.", req.profile),
            };
            return Err(DelegationError::BadRequest(reason));
        }

        if !profile.allows_delegation() {
            return Err(DelegationError::Forbidden(format!(
                "Profile '{}' is not enabled for delegation. Enable 'Allow delegation' in Settings → Profiles.",
                req.profile
            )));
        }

        let target_provider = eliv_providers::provider_for(profile.harness);
        if target_provider.launch_prompt_delivery() == eliv_providers::LaunchPromptDelivery::Argument {
            let program = eliv_providers::util::resolve_binary(&profile.binary);
            if eliv_providers::is_batch_shim(&program) {
                return Err(DelegationError::BadRequest(format!(
                    "Profile '{}' runs through a batch file ({}), which cannot take a delegated prompt safely. Point the profile's `binary` at the program itself.",
                    req.profile,
                    program.display()
                )));
            }
        }

        let (project_id, cwd, parent_session_id, parent_title, parent_depth) =
            resolve_parent_and_workspace(state, req.parent_session_id.as_deref(), req.cwd.as_deref())?;
        state
            .project_launch(&project_id)
            .check_shim(&profile, &format!("Profile '{}'", req.profile))
            .map_err(DelegationError::BadRequest)?;

        let effective_parent_depth = parent_depth.max(req.parent_depth.unwrap_or(0));
        let child_depth = effective_parent_depth + 1;
        let max_depth = state.config.delegation.max_depth;
        if child_depth > max_depth {
            return Err(DelegationError::BadRequest(format!(
                "Delegation nesting depth limit reached (depth {child_depth} > max_depth {max_depth})."
            )));
        }

        let (title, title_source, title_origin) = match req
            .title
            .as_deref()
            .and_then(eliv_core::titles::clean_manual_title)
        {
            Some(t) => (t, TitleSource::User, eliv_core::TitleOrigin::User),
            None => (
                summarize_prompt_title(&prompt),
                TitleSource::Auto,
                eliv_core::TitleOrigin::Prompt,
            ),
        };

        let session_id = ulid::Ulid::new().to_string();
        let started_at = now_ms();

        let session = state
            .db
            .create_session(NewSession {
                id: &session_id,
                project_id: &project_id,
                profile_name: &req.profile,
                harness: profile.harness,
                kind: SessionKind::Delegated,
                parent_session_id: parent_session_id.as_deref(),
                title: &title,
                title_source,
                status: SessionStatus::Starting,
                cwd: &cwd,
                native_session_id: None,
                transcript_path: None,
                git: GitSnapshot::default(),
                created_at: None,
                last_activity_at: None,
            })
            .map_err(|e| DelegationError::Internal(e.to_string()))?;
        let _ = state.db.set_session_title_meta(
            &session_id,
            eliv_core::SessionTitleMeta {
                origin: title_origin,
                file_len: 0,
                mtime_ms: 0,
            },
        );

        let run_rec = DelegationRunRecord {
            session_id: session_id.clone(),
            prompt: prompt.clone(),
            state: DelegationState::Queued,
            model_override: req.model.clone(),
            effort_override: req.effort.clone(),
            result_summary: None,
            last_message: None,
            replied_seq: None,
            user_stepped_in: false,
            started_at,
            finished_at: None,
        };
        state
            .db
            .create_delegation_run(&run_rec)
            .map_err(|e| DelegationError::Internal(e.to_string()))?;

        state
            .db
            .insert_delegation_message(&session_id, 0, &prompt, None, None)
            .map_err(|e| DelegationError::Internal(e.to_string()))?;

        let max_concurrent = state.config.delegation.max_concurrent_per_profile.max(1);
        let should_spawn_now = {
            let mut guard = self.lock();
            let active_for_profile = count_running_for_profile(&guard, &req.profile);
            guard.runs.insert(
                session_id.clone(),
                LiveRun {
                    machine: RunMachine::new_queued(),
                    profile_name: req.profile.clone(),
                    harness: profile.harness,
                    parent_title: parent_title.clone(),
                    depth: child_depth,
                    ever_started_turn: false,
                    restarting_for_resume: false,
                    inbox_listeners: 0,
                    last_user_input_ms: None,
                    wait_notify: Arc::new(Notify::new()),
                    inbox_notify: Arc::new(Notify::new()),
                },
            );
            if active_for_profile < max_concurrent {
                true
            } else {
                guard
                    .queues
                    .entry(req.profile.clone())
                    .or_default()
                    .push_back(QueuedLaunch {
                        session_id: session_id.clone(),
                        profile_name: req.profile.clone(),
                        prompt: prompt.clone(),
                        model_override: req.model.clone(),
                        effort_override: req.effort.clone(),
                        depth: child_depth,
                    });
                false
            }
        };

        if should_spawn_now {
            self.spawn_queued_launch(
                state,
                QueuedLaunch {
                    session_id: session_id.clone(),
                    profile_name: req.profile,
                    prompt,
                    model_override: req.model,
                    effort_override: req.effort,
                    depth: child_depth,
                },
            );
        } else {
            let view = state.session_view(session);
            state.broadcast(ServerEvent::SessionUpsert { session: view });
            self.broadcast_update(state, &session_id);
        }

        self.build_run_view(state, &session_id)?
            .ok_or_else(|| DelegationError::NotFound(format!("Run {session_id} not found")))
    }

    fn spawn_queued_launch(&self, state: &Arc<AppState>, launch: QueuedLaunch) {
        let Some(session) = state.db.get_session(&launch.session_id).ok().flatten() else {
            return;
        };
        let Some(profile) = state.profile_config(&launch.profile_name) else {
            self.mark_spawn_failure(
                state,
                &launch.session_id,
                format!("Profile '{}' is no longer configured", launch.profile_name),
            );
            return;
        };
        if profile.harness != session.harness || !profile.allows_delegation() {
            self.mark_spawn_failure(state, &launch.session_id, "Delegation is no longer enabled for this profile".into());
            return;
        }
        let project_launch = state.project_launch(&session.project_id);
        if let Err(reason) =
            project_launch.check_shim(&profile, &format!("Profile '{}'", launch.profile_name))
        {
            self.mark_spawn_failure(state, &launch.session_id, reason);
            return;
        }
        let provider = eliv_providers::provider_for(profile.harness);
        let initial_via_inbox = provider.initial_prompt_via_inbox();

        let parent_title = {
            let mut guard = self.lock();
            let Some(live) = guard.runs.get_mut(&launch.session_id) else {
                return;
            };
            if live.machine.state == DelegationState::Cancelled {
                return;
            }
            live.machine.on_spawned(!initial_via_inbox);
            live.parent_title.clone()
        };

        if !initial_via_inbox {
            let _ = state
                .db
                .mark_messages_delivered(&launch.session_id, 0, "launch");
        }
        let _ = state.db.update_delegation_run(
            &launch.session_id,
            DelegationState::Running,
            None,
            None,
            None,
            None,
        );

        let framed = format_child_preamble(&parent_title, &launch.session_id, &launch.prompt);
        let ctx = SessionContext {
            session_id: &session.id,
            project_id: &session.project_id,
            profile_name: &session.profile_name,
            cwd: FsPath::new(&session.cwd),
            eliv_url: &state.eliv_url,
            data_dir: &state.data_dir,
            eliv_exe: state.eliv_exe.as_deref(),
            project_args: project_launch.args_for(profile.harness),
            project_env: &project_launch.env,
            attachment_dir: None,
        };
        let spec = provider.build_delegate_spec(
            &profile,
            &ctx,
            &framed,
            launch.model_override.as_deref(),
            launch.effort_override.as_deref(),
            launch.depth,
        );

        if let Some(ref native_id) = spec.assigned_native_id {
            let _ = state
                .db
                .update_session_native(&launch.session_id, Some(native_id), None);
        }

        if let Err(err) = state.spawn_session_pty(
            launch.session_id.clone(),
            profile.harness,
            &spec,
            120,
            36,
        ) {
            self.mark_spawn_failure(
                state,
                &launch.session_id,
                format!("Failed to spawn delegated child: {err}"),
            );
            self.drain_profile_queue(state, &launch.profile_name);
            return;
        }

        if let Ok(Some(updated)) = state.db.get_session(&launch.session_id) {
            let view = state.session_view(updated);
            state.broadcast(ServerEvent::SessionUpsert { session: view });
        }
        self.broadcast_update(state, &launch.session_id);
        state.spawn_git_refresh(launch.session_id.clone(), session.cwd);
        self.spawn_startup_prompt_timer(state, launch.session_id);
    }

    fn spawn_startup_prompt_timer(&self, state: &Arc<AppState>, session_id: String) {
        let timeout_secs = state.config.delegation.startup_prompt_timeout_secs;
        if timeout_secs == 0 {
            return;
        }
        let state = Arc::clone(state);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(timeout_secs)).await;
            let still_unstarted = {
                let guard = state.delegations.lock();
                guard.runs.get(&session_id).is_some_and(|live| {
                    live.machine.state == DelegationState::Running && !live.ever_started_turn
                })
            };
            if !still_unstarted || !state.pty.is_alive(&session_id) {
                return;
            }
            if let Ok(Some(updated)) = state.db.update_session_status(
                &session_id,
                SessionStatus::Waiting,
                None,
                Some("Waiting at startup prompt — check terminal"),
                false,
            ) {
                let view = state.session_view(updated);
                state.broadcast(ServerEvent::SessionUpsert { session: view });
                state.delegations.broadcast_update(&state, &session_id);
            }
        });
    }

    fn mark_spawn_failure(&self, state: &Arc<AppState>, session_id: &str, message: String) {
        let wait_notify = {
            let mut guard = self.lock();
            if let Some(live) = guard.runs.get_mut(session_id) {
                live.machine.on_process_exit();
                Some(Arc::clone(&live.wait_notify))
            } else {
                None
            }
        };
        let _ = state.db.update_session_status(
            session_id,
            SessionStatus::Error,
            None,
            Some(&message),
            false,
        );
        let _ = state.db.update_delegation_run(
            session_id,
            DelegationState::Failed,
            None,
            None,
            None,
            Some(now_ms()),
        );
        if let Ok(Some(rec)) = state.db.get_session(session_id) {
            state.broadcast(ServerEvent::SessionUpsert {
                session: state.session_view(rec),
            });
        }
        self.broadcast_update(state, session_id);
        if let Some(n) = wait_notify {
            n.notify_waiters();
        }
    }

    pub fn drain_profile_queue(&self, state: &Arc<AppState>, profile_name: &str) {
        let max_concurrent = state.config.delegation.max_concurrent_per_profile.max(1);
        loop {
            let next = {
                let mut guard = self.lock();
                let active = count_running_for_profile(&guard, profile_name);
                if active >= max_concurrent {
                    None
                } else {
                    let CoordinatorInner { runs, queues } = &mut *guard;
                    let mut popped = None;
                    if let Some(q) = queues.get_mut(profile_name) {
                        while let Some(candidate) = q.pop_front() {
                            let still_queued = runs
                                .get(&candidate.session_id)
                                .is_some_and(|r| r.machine.state == DelegationState::Queued);
                            if still_queued {
                                popped = Some(candidate);
                                break;
                            }
                        }
                    }
                    popped
                }
            };
            match next {
                Some(launch) => self.spawn_queued_launch(state, launch),
                None => break,
            }
        }
    }

    /// Processes a normalized lifecycle hook for a delegated session.
    /// Returns optional harness-specific JSON output (e.g. Claude PostToolUse `additionalContext`).
    pub async fn handle_hook(
        &self,
        state: &Arc<AppState>,
        session: &SessionRecord,
        prev_status: SessionStatus,
        norm: &eliv_providers::NormalizedHookEvent,
    ) -> Option<Value> {
        if session.kind != SessionKind::Delegated {
            return None;
        }
        self.ensure_live_run(state, session);

        // If status moved away from Waiting, wake any inbox listener that was holding messages.
        if prev_status == SessionStatus::Waiting && session.status != SessionStatus::Waiting {
            self.notify_inbox(&session.id);
        }

        // A Codex Stop may continue the same request if a follow-up arrived
        // after the last tool. Withhold the old reply until that work finishes.
        let continue_codex = session.harness == HarnessKind::Codex
            && matches!(norm.turn_event, Some(TurnHookEvent::TurnEnd { error: None, .. }))
            && self.lock().runs.get(&session.id).is_some_and(|r| r.machine.turn_active);
        if (norm.is_post_tool_checkpoint || continue_codex)
            && let Some(output) = self.try_deliver_hook_messages(state, session, continue_codex)
        {
            return Some(output);
        }

        // 2. Turn start / turn end tracking.
        match &norm.turn_event {
            Some(TurnHookEvent::TurnStart) => {
                let mut guard = self.lock();
                if let Some(live) = guard.runs.get_mut(&session.id) {
                    live.ever_started_turn = true;
                    live.machine.on_turn_start();
                }
            }
            Some(TurnHookEvent::TurnEnd {
                last_assistant_message,
                error,
                ..
            }) => {
                let is_turn_active = {
                    let guard = self.lock();
                    guard
                        .runs
                        .get(&session.id)
                        .is_some_and(|live| live.machine.turn_active)
                };
                if !is_turn_active {
                    return None;
                }

                let reply_text = if let Some(msg) = last_assistant_message
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    Some(msg.to_string())
                } else if session.harness == HarnessKind::Codex && error.is_some() {
                    // An interrupted turn has no final answer. Do not report the previous turn's reply.
                    None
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

                let (outcome, profile_name, wait_notify, inbox_notify) = {
                    let mut guard = self.lock();
                    let live = guard.runs.get_mut(&session.id)?;
                    let outcome = match error {
                        Some(err) => live.machine.on_turn_error(err.clone(), reply_text),
                        None => live.machine.on_turn_end(reply_text),
                    };
                    (
                        outcome,
                        live.profile_name.clone(),
                        Arc::clone(&live.wait_notify),
                        Arc::clone(&live.inbox_notify),
                    )
                };

                match outcome {
                    TurnEndOutcome::IgnoredNoActiveTurn => {}
                    TurnEndOutcome::UserTurnIgnored { last_message } => {
                        if let Some(msg) = last_message.as_deref()
                            && let Ok(Some(run)) = state.db.get_delegation_run(&session.id)
                        {
                            let _ = state.db.update_delegation_run(
                                &session.id,
                                run.state,
                                None,
                                Some(msg),
                                None,
                                run.finished_at,
                            );
                        }
                    }
                    TurnEndOutcome::WithheldPendingDelivery { last_message } => {
                        let _ = state.db.update_delegation_run(
                            &session.id,
                            DelegationState::Running,
                            None,
                            last_message.as_deref(),
                            None,
                            None,
                        );
                        self.broadcast_update(state, &session.id);
                        inbox_notify.notify_waiters();
                    }
                    TurnEndOutcome::Replied { replied_seq, reply } => {
                        let ts = now_ms();
                        let _ = state.db.update_delegation_run(
                            &session.id,
                            DelegationState::Replied,
                            reply.as_deref(),
                            reply.as_deref(),
                            Some(replied_seq),
                            Some(ts),
                        );
                        wait_notify.notify_waiters();
                        self.broadcast_update(state, &session.id);
                        if let Ok(Some(rec)) = state.db.get_session(&session.id) {
                            state.broadcast(ServerEvent::SessionUpsert {
                                session: state.session_view(rec),
                            });
                        }
                        self.drain_profile_queue(state, &profile_name);
                    }
                    TurnEndOutcome::Failed {
                        error,
                        last_message,
                    } => {
                        // The session row already carries `error` (status `error`) from the hook's
                        // status update; the run view surfaces it as `error_message`.
                        let _ = state.db.update_delegation_run(
                            &session.id,
                            DelegationState::Failed,
                            None,
                            last_message.as_deref(),
                            None,
                            Some(now_ms()),
                        );
                        warn!(session_id = %session.id, error = %error, "delegated run failed on harness error");
                        wait_notify.notify_waiters();
                        self.broadcast_update(state, &session.id);
                        if let Ok(Some(rec)) = state.db.get_session(&session.id) {
                            state.broadcast(ServerEvent::SessionUpsert {
                                session: state.session_view(rec),
                            });
                        }
                        self.drain_profile_queue(state, &profile_name);
                    }
                }
            }
            None => {}
        }

        None
    }

    fn try_deliver_hook_messages(
        &self,
        state: &Arc<AppState>,
        session: &SessionRecord,
        continue_codex: bool,
    ) -> Option<Value> {
        if session.status == SessionStatus::Waiting {
            return None;
        }
        let (has_pending, parent_title) = {
            let guard = self.lock();
            let live = guard.runs.get(&session.id)?;
            (live.machine.has_undelivered_messages(), live.parent_title.clone())
        };
        if !has_pending {
            return None;
        }
        let undelivered = state.db.list_undelivered_messages(&session.id).ok()?;
        let followups: Vec<_> = undelivered.into_iter().filter(|m| m.seq > 0).collect();
        if followups.is_empty() {
            return None;
        }
        let max_seq = followups.last()?.seq;
        let bodies: Vec<&str> = followups.iter().map(|m| m.body.as_str()).collect();
        let formatted = format_batched_followups(&parent_title, &session.id, &bodies);
        let (output, via) = if continue_codex {
            (serde_json::json!({"decision": "block", "reason": formatted}), "codex_stop")
        } else {
            (eliv_providers::format_post_tool_context_output(session.harness, &formatted)?, "post_tool_use")
        };

        state.db.mark_messages_delivered(&session.id, max_seq, via).ok()?;
        {
            let mut guard = self.lock();
            if let Some(live) = guard.runs.get_mut(&session.id) {
                live.machine.on_messages_delivered(max_seq);
            }
        }
        self.broadcast_update(state, &session.id);
        if let Ok(Some(rec)) = state.db.get_session(&session.id) {
            state.broadcast(ServerEvent::SessionUpsert {
                session: state.session_view(rec),
            });
        }
        Some(output)
    }

    /// Long-polls undelivered parent messages for `pi-eliv.ts` or Claude's `wait-inbox` hook.
    pub async fn poll_inbox(
        &self,
        state: &Arc<AppState>,
        session_id: &str,
        wait_secs: u64,
        via: &str,
    ) -> Result<InboxPollResp, DelegationError> {
        let Some(session) = state
            .db
            .get_session(session_id)
            .map_err(|e| DelegationError::Internal(e.to_string()))?
        else {
            return Err(DelegationError::NotFound(format!(
                "Session {session_id} not found"
            )));
        };
        if session.kind != SessionKind::Delegated {
            return Ok(InboxPollResp {
                messages: Vec::new(),
            });
        }
        self.ensure_live_run(state, &session);

        let inbox_notify = {
            let mut guard = self.lock();
            let Some(live) = guard.runs.get_mut(session_id) else {
                return Err(DelegationError::NotFound(format!(
                    "Run {session_id} not found"
                )));
            };
            live.inbox_listeners += 1;
            Arc::clone(&live.inbox_notify)
        };
        let _listener_guard = ListenerGuard {
            state: Arc::clone(state),
            session_id: session_id.to_string(),
        };

        let deadline = tokio::time::Instant::now() + Duration::from_secs(wait_secs.min(110));

        loop {
            let notified = inbox_notify.notified();

            let Some(cur_session) = state
                .db
                .get_session(session_id)
                .map_err(|e| DelegationError::Internal(e.to_string()))?
            else {
                return Err(DelegationError::NotFound(format!(
                    "Session {session_id} not found"
                )));
            };
            if cur_session.status == SessionStatus::Settled {
                return Err(DelegationError::Conflict("Session is settled".to_string()));
            }
            let (is_cancelled, parent_title) = {
                let guard = self.lock();
                match guard.runs.get(session_id) {
                    Some(live) => (
                        live.machine.state == DelegationState::Cancelled,
                        live.parent_title.clone(),
                    ),
                    None => (true, "parent".to_string()),
                }
            };
            if is_cancelled {
                return Err(DelegationError::Conflict("Run is cancelled".to_string()));
            }

            // Hold messages while the child is waiting on a human approval prompt.
            if cur_session.status != SessionStatus::Waiting {
                let pending = state
                    .db
                    .list_undelivered_messages(session_id)
                    .map_err(|e| DelegationError::Internal(e.to_string()))?;
                if !pending.is_empty() {
                    let max_seq = pending.last().map(|m| m.seq).unwrap_or(0);
                    let mut items = Vec::new();
                    let mut followups: Vec<&str> = Vec::new();
                    let mut last_followup_seq = 0;

                    for msg in &pending {
                        if msg.seq == 0 {
                            items.push(InboxPollItem {
                                seq: 0,
                                text: format_child_preamble(&parent_title, session_id, &msg.body),
                            });
                        } else {
                            followups.push(msg.body.as_str());
                            last_followup_seq = msg.seq;
                        }
                    }
                    if !followups.is_empty() {
                        items.push(InboxPollItem {
                            seq: last_followup_seq,
                            text: format_batched_followups(&parent_title, session_id, &followups),
                        });
                    }

                    let _ = state.db.mark_messages_delivered(session_id, max_seq, via);
                    {
                        let mut guard = self.lock();
                        if let Some(live) = guard.runs.get_mut(session_id) {
                            live.machine.on_messages_delivered(max_seq);
                        }
                    }
                    self.broadcast_update(state, session_id);
                    if let Ok(Some(rec)) = state.db.get_session(session_id) {
                        state.broadcast(ServerEvent::SessionUpsert {
                            session: state.session_view(rec),
                        });
                    }
                    return Ok(InboxPollResp { messages: items });
                }
            }

            let now = tokio::time::Instant::now();
            if now >= deadline {
                return Ok(InboxPollResp {
                    messages: Vec::new(),
                });
            }
            tokio::select! {
                _ = notified => {}
                _ = tokio::time::sleep_until(deadline) => {
                    return Ok(InboxPollResp { messages: Vec::new() });
                }
            }
        }
    }

    /// Queues a follow-up parent message for a delegated child and triggers delivery/resume as needed.
    pub async fn send_message(
        &self,
        state: &Arc<AppState>,
        session_id: &str,
        body: &str,
    ) -> Result<SendMessageResp, DelegationError> {
        let body = body.trim();
        if body.is_empty() {
            return Err(DelegationError::BadRequest(
                "Message body cannot be empty".to_string(),
            ));
        }

        let session = state
            .db
            .get_session(session_id)
            .map_err(|e| DelegationError::Internal(e.to_string()))?
            .ok_or_else(|| DelegationError::NotFound(format!("Run {session_id} not found")))?;
        if session.kind != SessionKind::Delegated {
            return Err(DelegationError::BadRequest(format!(
                "Session {session_id} is not a delegated run"
            )));
        }
        if session.status == SessionStatus::Settled {
            return Err(DelegationError::Conflict(
                "Session is settled — start a new delegation instead".to_string(),
            ));
        }
        self.ensure_live_run(state, &session);

        if session.harness == HarnessKind::Codex {
            check_codex_target(state, &session.profile_name)?;
        }

        // Check cancellation (and Codex resume readiness) before inserting a message.
        {
            let guard = self.lock();
            if let Some(run) = guard.runs.get(session_id) {
                if run.machine.state == DelegationState::Cancelled {
                    return Err(DelegationError::Conflict(
                        "Run was cancelled — start a new delegation instead".to_string(),
                    ));
                }
                if session.harness == HarnessKind::Codex
                    && run.machine.state != DelegationState::Queued
                    && session.status != SessionStatus::Waiting
                    && !state.pty.is_alive(session_id)
                    && session.native_session_id.is_none()
                {
                    return Err(DelegationError::Conflict(
                        "Cannot resume a Codex child without its native thread ID".into(),
                    ));
                }
            }
        }

        let msg = state
            .db
            .enqueue_delegation_message(session_id, body)
            .map_err(|e| DelegationError::Internal(e.to_string()))?;

        let (
            next_state,
            harness,
            turn_active,
            inbox_listeners,
            recent_user_input,
            depth,
            parent_title,
            inbox_notify,
        ) = {
            let mut guard = self.lock();
            let Some(live) = guard.runs.get_mut(session_id) else {
                return Err(DelegationError::NotFound(format!("Run {session_id} not found")));
            };
            let st = live
                .machine
                .on_message_queued(msg.seq)
                .map_err(|err| match err {
                    QueueMessageError::RunCancelled => DelegationError::Conflict(
                        "Run was cancelled — start a new delegation instead".to_string(),
                    ),
                })?;
            let recent_input = live
                .last_user_input_ms
                .is_some_and(|ts| now_ms().saturating_sub(ts) < RECENT_USER_INPUT_GUARD_MS);
            (
                st,
                live.harness,
                live.machine.turn_active,
                live.inbox_listeners,
                recent_input,
                live.depth,
                live.parent_title.clone(),
                Arc::clone(&live.inbox_notify),
            )
        };

        let _ = state
            .db
            .update_delegation_run(session_id, next_state, None, None, None, None);

        let pty_alive = state.pty.is_alive(session_id);
        let delivery = if next_state == DelegationState::Queued {
            "queued (waiting for concurrency slot)".to_string()
        } else if session.status == SessionStatus::Waiting {
            "queued (waiting for approval)".to_string()
        } else if !pty_alive {
            // Child was stopped / failed: resume it with the pending message(s).
            self.resume_child_for_delivery(state, &session, depth, &parent_title)
                .await?;
            "resuming".to_string()
        } else if inbox_listeners > 0 {
            inbox_notify.notify_waiters();
            if turn_active {
                "working — delivers after current step".to_string()
            } else {
                "waking".to_string()
            }
        } else if harness == HarnessKind::Codex
            && (session.native_session_id.is_none()
                || session.status == SessionStatus::Starting
                || self.lock().runs.get(session_id).is_some_and(|r| !r.ever_started_turn))
        {
            "queued (waiting for Codex to start)".to_string()
        } else if turn_active {
            if matches!(harness, HarnessKind::Claude | HarnessKind::Codex) {
                "working — delivers after current tool".to_string()
            } else {
                "working — delivers after current step".to_string()
            }
        } else if harness == HarnessKind::Codex && session.status == SessionStatus::Working {
            "queued (waiting for Codex hooks)".to_string()
        } else if matches!(harness, HarnessKind::Claude | HarnessKind::Codex) {
            // Guard against recent human typing before restarting an idle PTY.
            if recent_user_input {
                "queued — user recently typed in terminal".to_string()
            } else {
                self.handoff_idle_pty_for_resume(state, &session, depth, &parent_title)
                    .await?;
                "resuming idle session".to_string()
            }
        } else {
            inbox_notify.notify_waiters();
            "queued".to_string()
        };

        self.broadcast_update(state, session_id);
        if let Ok(Some(rec)) = state.db.get_session(session_id) {
            state.broadcast(ServerEvent::SessionUpsert {
                session: state.session_view(rec),
            });
        }

        Ok(SendMessageResp {
            run_id: session_id.to_string(),
            seq: msg.seq,
            state: next_state,
            delivery,
        })
    }

    /// A message can arrive after Codex's Stop hook returned but before the
    /// terminal reported Done. Drain it only once that same child is idle.
    pub(crate) async fn on_codex_done(&self, state: &Arc<AppState>, session: &SessionRecord) {
        if session.status != SessionStatus::Idle || session.native_session_id.is_none()
            || !state.pty.is_alive(&session.id)
        {
            return;
        }
        let (depth, parent_title) = {
            let guard = self.lock();
            let Some(live) = guard.runs.get(&session.id) else { return };
            if !live.ever_started_turn || live.machine.turn_active || live.restarting_for_resume
                || live.machine.state != DelegationState::Running || !live.machine.has_undelivered_messages()
                || live.last_user_input_ms.is_some_and(|ts| now_ms().saturating_sub(ts) < RECENT_USER_INPUT_GUARD_MS)
            {
                return;
            }
            (live.depth, live.parent_title.clone())
        };
        if let Err(err) = self.handoff_idle_pty_for_resume(state, session, depth, &parent_title).await {
            warn!(session_id = %session.id, ?err, "failed to deliver a pending Codex follow-up");
        }
    }

    async fn handoff_idle_pty_for_resume(
        &self,
        state: &Arc<AppState>,
        session: &SessionRecord,
        depth: u32,
        parent_title: &str,
    ) -> Result<(), DelegationError> {
        if session.harness == HarnessKind::Codex {
            check_codex_target(state, &session.profile_name)?;
            if !state.db.get_session(&session.id).ok().flatten().is_some_and(|s| {
                matches!(s.status, SessionStatus::Idle | SessionStatus::Error)
            }) {
                return Ok(());
            }
        }
        {
            let mut guard = self.lock();
            if let Some(live) = guard.runs.get_mut(&session.id) {
                if live.restarting_for_resume || (session.harness == HarnessKind::Codex
                    && (live.machine.turn_active || !live.machine.has_undelivered_messages()))
                {
                    return Ok(());
                }
                live.restarting_for_resume = true;
            }
        }
        state.pty.kill(&session.id);
        // Wait briefly for the old idle PTY process to exit cleanly so two instances
        // never race on the same native transcript file.
        for _ in 0..12 {
            if !state.pty.is_alive(&session.id) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let res = self
            .resume_child_for_delivery(state, session, depth, parent_title)
            .await;
        {
            let mut guard = self.lock();
            if let Some(live) = guard.runs.get_mut(&session.id) {
                live.restarting_for_resume = false;
            }
        }
        res
    }

    async fn resume_child_for_delivery(
        &self,
        state: &Arc<AppState>,
        session: &SessionRecord,
        depth: u32,
        parent_title: &str,
    ) -> Result<(), DelegationError> {
        let profile = state
            .profile_config(&session.profile_name)
            .ok_or_else(|| {
                DelegationError::BadRequest(format!(
                    "Profile '{}' is no longer configured",
                    session.profile_name
                ))
            })?;
        if session.harness == HarnessKind::Codex && session.native_session_id.is_none() {
            return Err(DelegationError::Conflict("Cannot resume a Codex child without its native thread ID".into()));
        }
        let project_launch = state.project_launch(&session.project_id);
        project_launch
            .check_shim(&profile, &format!("Profile '{}'", session.profile_name))
            .map_err(DelegationError::BadRequest)?;
        let provider = eliv_providers::provider_for(profile.harness);

        let (followup_prompt, delivered_max_seq) = if provider.initial_prompt_via_inbox() {
            // Pi pulls all pending messages from inbox once resumed.
            (None, None)
        } else {
            let pending = state
                .db
                .list_undelivered_messages(&session.id)
                .map_err(|e| DelegationError::Internal(e.to_string()))?;
            if pending.is_empty() {
                (None, None)
            } else {
                let max_seq = pending.last().map(|m| m.seq);
                let text = if pending.len() == 1 && pending[0].seq == 0 {
                    format_child_preamble(parent_title, &session.id, &pending[0].body)
                } else {
                    let bodies: Vec<&str> = pending.iter().map(|m| m.body.as_str()).collect();
                    format_batched_followups(parent_title, &session.id, &bodies)
                };
                (Some(text), max_seq)
            }
        };

        let ctx = SessionContext {
            session_id: &session.id,
            project_id: &session.project_id,
            profile_name: &session.profile_name,
            cwd: FsPath::new(&session.cwd),
            eliv_url: &state.eliv_url,
            data_dir: &state.data_dir,
            eliv_exe: state.eliv_exe.as_deref(),
            project_args: project_launch.args_for(profile.harness),
            project_env: &project_launch.env,
            attachment_dir: None,
        };
        let spec = provider.build_delegate_resume_spec(
            &profile,
            session,
            &ctx,
            followup_prompt.as_deref(),
            depth,
        );

        if spec.assigned_native_id != session.native_session_id {
            let _ = state.db.update_session_native(
                &session.id,
                spec.assigned_native_id.as_deref(),
                None,
            );
        }

        state
            .spawn_session_pty(session.id.clone(), profile.harness, &spec, 120, 36)
            .map_err(|e| DelegationError::Internal(format!("Failed to resume child: {e}")))?;

        let _ = state
            .db
            .update_session_status(&session.id, SessionStatus::Starting, None, None, false);

        if let Some(max_seq) = delivered_max_seq {
            let via = if session.harness == HarnessKind::Codex { "codex_resume" } else { "claude_resume" };
            let _ = state.db.mark_messages_delivered(&session.id, max_seq, via);
            let mut guard = self.lock();
            if let Some(live) = guard.runs.get_mut(&session.id) {
                live.machine.on_messages_delivered(max_seq);
            }
        }
        Ok(())
    }

    /// Cancels a delegated run (queued or running), kills its PTY, and notifies waiters.
    pub async fn cancel_delegation(
        &self,
        state: &Arc<AppState>,
        session_id: &str,
    ) -> Result<DelegationRunView, DelegationError> {
        let session = state
            .db
            .get_session(session_id)
            .map_err(|e| DelegationError::Internal(e.to_string()))?
            .ok_or_else(|| DelegationError::NotFound(format!("Run {session_id} not found")))?;
        if session.kind != SessionKind::Delegated {
            return Err(DelegationError::BadRequest(format!(
                "Session {session_id} is not a delegated run"
            )));
        }
        self.ensure_live_run(state, &session);

        state.pty.kill(session_id);

        // Capture any partial assistant output from the transcript if none was recorded yet.
        let existing_last = state
            .db
            .get_delegation_run(session_id)
            .ok()
            .flatten()
            .and_then(|r| r.last_message);
        let partial = if existing_last.is_some() {
            existing_last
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

        let (transitioned, profile_name, wait_notify, inbox_notify) = {
            let mut guard = self.lock();
            // Remove from any profile queue first.
            if let Some(q) = guard.queues.get_mut(&session.profile_name) {
                q.retain(|item| item.session_id != session_id);
            }
            if let Some(live) = guard.runs.get_mut(session_id) {
                let changed = live.machine.on_cancel();
                (
                    changed,
                    live.profile_name.clone(),
                    Some(Arc::clone(&live.wait_notify)),
                    Some(Arc::clone(&live.inbox_notify)),
                )
            } else {
                (false, session.profile_name.clone(), None, None)
            }
        };

        if transitioned {
            let _ = state.db.update_delegation_run(
                session_id,
                DelegationState::Cancelled,
                None,
                partial.as_deref(),
                None,
                Some(now_ms()),
            );
        }
        if session.status != SessionStatus::Settled {
            let _ = state
                .db
                .update_session_status(session_id, SessionStatus::Idle, None, None, false);
        }

        if let Some(n) = wait_notify {
            n.notify_waiters();
        }
        if let Some(n) = inbox_notify {
            n.notify_waiters();
        }
        self.broadcast_update(state, session_id);
        if let Ok(Some(rec)) = state.db.get_session(session_id) {
            state.broadcast(ServerEvent::SessionUpsert {
                session: state.session_view(rec),
            });
        }
        self.drain_profile_queue(state, &profile_name);

        self.build_run_view(state, session_id)?
            .ok_or_else(|| DelegationError::NotFound(format!("Run {session_id} not found")))
    }

    /// Drops the in-memory run state of a deleted session.
    pub fn forget_run(&self, session_id: &str) {
        let mut guard = self.lock();
        guard.runs.remove(session_id);
        for queue in guard.queues.values_mut() {
            queue.retain(|item| item.session_id != session_id);
        }
    }

    /// Marks an active delegated run as cancelled if the user kills, settles, or deletes it directly.
    pub fn cancel_if_active_sync(&self, state: &Arc<AppState>, session_id: &str) {
        let (transitioned, profile_name, wait_notify, inbox_notify) = {
            let mut guard = self.lock();
            let Some(live) = guard.runs.get_mut(session_id) else {
                return;
            };
            let profile_name = live.profile_name.clone();
            let changed = live.machine.on_cancel();
            let w = Arc::clone(&live.wait_notify);
            let i = Arc::clone(&live.inbox_notify);
            if let Some(q) = guard.queues.get_mut(&profile_name) {
                q.retain(|item| item.session_id != session_id);
            }
            (changed, profile_name, w, i)
        };
        if transitioned {
            let _ = state.db.update_delegation_run(
                session_id,
                DelegationState::Cancelled,
                None,
                None,
                None,
                Some(now_ms()),
            );
            wait_notify.notify_waiters();
            inbox_notify.notify_waiters();
            self.broadcast_update(state, session_id);
            self.drain_profile_queue(state, &profile_name);
        }
    }

    /// Cancels active children and settles all idle/replied children when a parent session is settled.
    pub async fn cascade_parent_settle(&self, state: &Arc<AppState>, parent_session_id: &str) {
        let children = state
            .db
            .list_child_sessions(parent_session_id)
            .unwrap_or_default();
        for child in children {
            if child.status == SessionStatus::Settled {
                continue;
            }
            let is_active = state
                .db
                .get_delegation_run(&child.id)
                .ok()
                .flatten()
                .is_some_and(|r| r.state.is_active());
            if is_active {
                let _ = self.cancel_delegation(state, &child.id).await;
            } else {
                state.pty.kill(&child.id);
            }
            if let Ok(Some(updated)) = state.db.set_session_settled(&child.id, true) {
                crate::attachments::release_session_folder(state, &child.id);
                state.broadcast(ServerEvent::SessionUpsert {
                    session: state.session_view(updated),
                });
            }
        }
    }

    /// Called by `ws_pty` whenever the human user types into a child terminal.
    pub fn on_user_input(&self, state: &Arc<AppState>, session_id: &str) {
        let marked_new = {
            let mut guard = self.lock();
            let Some(live) = guard.runs.get_mut(session_id) else {
                return;
            };
            live.last_user_input_ms = Some(now_ms());
            live.machine.on_user_input()
        };
        if marked_new {
            let _ = state.db.mark_delegation_user_stepped_in(session_id);
            self.broadcast_update(state, session_id);
            if let Ok(Some(rec)) = state.db.get_session(session_id) {
                state.broadcast(ServerEvent::SessionUpsert {
                    session: state.session_view(rec),
                });
            }
        }
    }

    /// Called by `spawn_exit_handler` when a delegated child's PTY process exits unexpectedly.
    pub fn on_process_exit(&self, state: &Arc<AppState>, session_id: &str, exit_code: i32) {
        let (outcome, profile_name, wait_notify, inbox_notify) = {
            let mut guard = self.lock();
            let Some(live) = guard.runs.get_mut(session_id) else {
                return;
            };
            if live.restarting_for_resume {
                debug!(session_id, "ignoring exit during intentional idle resume handoff");
                return;
            }
            let outcome = live.machine.on_process_exit();
            (
                outcome,
                live.profile_name.clone(),
                Arc::clone(&live.wait_notify),
                Arc::clone(&live.inbox_notify),
            )
        };

        if let ExitOutcome::Failed { mut last_message } = outcome {
            if last_message.is_none()
                && let Ok(Some(sess)) = state.db.get_session(session_id)
            {
                let profile = state.profile_config(&sess.profile_name);
                last_message = eliv_providers::extract_last_assistant_reply(&sess, profile.as_ref());
            }
            let err_text = format!("Child process exited with code {exit_code} before replying");
            let _ = state.db.update_session_status(
                session_id,
                SessionStatus::Error,
                Some(exit_code),
                Some(&err_text),
                false,
            );
            let _ = state.db.update_delegation_run(
                session_id,
                DelegationState::Failed,
                None,
                last_message.as_deref(),
                None,
                Some(now_ms()),
            );
            warn!(session_id, exit_code, "delegated run failed on process exit");
            wait_notify.notify_waiters();
            inbox_notify.notify_waiters();
            self.broadcast_update(state, session_id);
            if let Ok(Some(rec)) = state.db.get_session(session_id) {
                state.broadcast(ServerEvent::SessionUpsert {
                    session: state.session_view(rec),
                });
            }
            self.drain_profile_queue(state, &profile_name);
        }
    }

    /// Fetches a single delegation run, optionally long-polling up to `wait_secs` until done.
    pub async fn get_delegation(
        &self,
        state: &Arc<AppState>,
        session_id: &str,
        wait_secs: u64,
    ) -> Result<DelegationRunView, DelegationError> {
        let initial = self
            .build_run_view(state, session_id)?
            .ok_or_else(|| DelegationError::NotFound(format!("Run {session_id} not found")))?;

        if wait_secs == 0 || run_view_is_wait_done(&initial) {
            return Ok(initial);
        }

        let session = state
            .db
            .get_session(session_id)
            .map_err(|e| DelegationError::Internal(e.to_string()))?
            .ok_or_else(|| DelegationError::NotFound(format!("Run {session_id} not found")))?;
        self.ensure_live_run(state, &session);

        let wait_notify = {
            let guard = self.lock();
            guard
                .runs
                .get(session_id)
                .map(|r| Arc::clone(&r.wait_notify))
        };
        let Some(notify) = wait_notify else {
            return Ok(initial);
        };

        let deadline = tokio::time::Instant::now() + Duration::from_secs(wait_secs.min(60));
        loop {
            let notified = notify.notified();
            let current = self
                .build_run_view(state, session_id)?
                .ok_or_else(|| DelegationError::NotFound(format!("Run {session_id} not found")))?;
            if run_view_is_wait_done(&current) {
                return Ok(current);
            }
            let now = tokio::time::Instant::now();
            if now >= deadline {
                return Ok(current);
            }
            tokio::select! {
                _ = notified => {}
                _ = tokio::time::sleep_until(deadline) => {
                    return self
                        .build_run_view(state, session_id)?
                        .ok_or_else(|| DelegationError::NotFound(format!("Run {session_id} not found")));
                }
            }
        }
    }

    pub fn list_delegations(
        &self,
        state: &Arc<AppState>,
        parent_session_id: Option<&str>,
    ) -> Result<Vec<DelegationRunView>, DelegationError> {
        let rows = state
            .db
            .list_delegation_runs(parent_session_id)
            .map_err(|e| DelegationError::Internal(e.to_string()))?;
        let alive = state.pty.alive_ids();
        let mut out = Vec::with_capacity(rows.len());
        for (session, run) in rows {
            let is_alive = alive.contains(&session.id);
            let messages = state
                .db
                .list_delegation_messages(&session.id)
                .unwrap_or_default();
            out.push(compose_run_view(session, run, messages, is_alive));
        }
        Ok(out)
    }

    pub fn build_run_view(
        &self,
        state: &Arc<AppState>,
        session_id: &str,
    ) -> Result<Option<DelegationRunView>, DelegationError> {
        let Some(session) = state
            .db
            .get_session(session_id)
            .map_err(|e| DelegationError::Internal(e.to_string()))?
        else {
            return Ok(None);
        };
        let Some(run) = state
            .db
            .get_delegation_run(session_id)
            .map_err(|e| DelegationError::Internal(e.to_string()))?
        else {
            return Ok(None);
        };
        let messages = state
            .db
            .list_delegation_messages(session_id)
            .map_err(|e| DelegationError::Internal(e.to_string()))?;
        let pty_alive = state.pty.is_alive(session_id);
        Ok(Some(compose_run_view(session, run, messages, pty_alive)))
    }

    fn ensure_live_run(&self, state: &Arc<AppState>, session: &SessionRecord) {
        {
            let guard = self.lock();
            if guard.runs.contains_key(&session.id) {
                return;
            }
        }
        let Some(run) = state.db.get_delegation_run(&session.id).ok().flatten() else {
            return;
        };
        let messages = state
            .db
            .list_delegation_messages(&session.id)
            .unwrap_or_default();
        let latest_seq = messages.iter().map(|m| m.seq).max().unwrap_or(0);
        let delivered_seq = messages
            .iter()
            .filter(|m| m.delivered_at.is_some())
            .map(|m| m.seq)
            .max();
        let parent_title = session
            .parent_session_id
            .as_deref()
            .and_then(|pid| state.db.get_session(pid).ok().flatten())
            .map(|p| p.title)
            .unwrap_or_else(|| "parent".to_string());
        let depth = compute_session_depth(state, session.parent_session_id.as_deref()) + 1;

        let machine = RunMachine::restore(
            run.state,
            latest_seq,
            delivered_seq,
            run.replied_seq,
            run.user_stepped_in,
            run.last_message,
            run.result_summary,
        );

        let mut guard = self.lock();
        guard.runs.entry(session.id.clone()).or_insert_with(|| LiveRun {
            machine,
            profile_name: session.profile_name.clone(),
            harness: session.harness,
            parent_title,
            depth,
            ever_started_turn: run.state != DelegationState::Queued,
            restarting_for_resume: false,
            inbox_listeners: 0,
            last_user_input_ms: None,
            wait_notify: Arc::new(Notify::new()),
            inbox_notify: Arc::new(Notify::new()),
        });
    }

    /// Wakes held inbox listeners when a delegated child leaves `Waiting` via a non-hook status
    /// signal (e.g. OSC 7501) and broadcasts its updated delegation status.
    pub fn on_status_change(
        &self,
        state: &Arc<AppState>,
        session: &SessionRecord,
        prev_status: SessionStatus,
    ) {
        if session.kind != SessionKind::Delegated {
            return;
        }
        if prev_status == SessionStatus::Waiting && session.status != SessionStatus::Waiting {
            self.notify_inbox(&session.id);
        }
        if prev_status != session.status {
            self.broadcast_update(state, &session.id);
        }
    }

    fn broadcast_update(&self, state: &Arc<AppState>, session_id: &str) {
        let Ok(Some(session)) = state.db.get_session(session_id) else {
            return;
        };
        let Ok(Some(summary)) = state.db.get_delegation_summary(session_id) else {
            return;
        };
        state.broadcast(ServerEvent::DelegationUpdated {
            session_id: session.id,
            parent_session_id: session.parent_session_id,
            state: summary.state,
            status: session.status,
            result_summary: summary.result_summary,
            queued_messages: summary.queued_messages,
            user_stepped_in: summary.user_stepped_in,
            finished_at: summary.finished_at,
        });
    }
}

fn count_running_for_profile(inner: &CoordinatorInner, profile_name: &str) -> usize {
    inner
        .runs
        .values()
        .filter(|r| r.profile_name == profile_name && r.machine.state == DelegationState::Running)
        .count()
}

fn run_view_is_wait_done(view: &DelegationRunView) -> bool {
    match view.state {
        DelegationState::Queued | DelegationState::Running => false,
        DelegationState::Failed | DelegationState::Cancelled => true,
        DelegationState::Replied => {
            view.queued_messages == 0 && view.replied_seq.is_some_and(|r| r >= view.latest_seq)
        }
    }
}

fn compose_run_view(
    session: SessionRecord,
    run: DelegationRunRecord,
    messages: Vec<eliv_core::DelegationMessageRecord>,
    pty_alive: bool,
) -> DelegationRunView {
    let latest_seq = messages.iter().map(|m| m.seq).max().unwrap_or(0);
    let queued_messages = messages.iter().filter(|m| m.delivered_at.is_none()).count();
    DelegationRunView {
        run_id: session.id,
        parent_session_id: session.parent_session_id,
        project_id: session.project_id,
        profile_name: session.profile_name,
        harness: session.harness,
        title: session.title,
        session_status: session.status,
        pty_alive,
        state: run.state,
        prompt: run.prompt,
        model_override: run.model_override,
        effort_override: run.effort_override,
        result_summary: run.result_summary,
        last_message: run.last_message,
        replied_seq: run.replied_seq,
        latest_seq,
        queued_messages,
        user_stepped_in: run.user_stepped_in,
        exit_code: session.exit_code,
        error_message: session.error_message,
        transcript_path: session.transcript_path,
        started_at: run.started_at,
        finished_at: run.finished_at,
        messages,
    }
}

fn compute_session_depth(state: &AppState, session_id: Option<&str>) -> u32 {
    let mut depth = 0u32;
    let mut current = session_id.map(str::to_string);
    while let Some(id) = current {
        if depth >= 16 {
            break;
        }
        let Ok(Some(rec)) = state.db.get_session(&id) else {
            break;
        };
        if rec.parent_session_id.is_some() {
            depth += 1;
        }
        current = rec.parent_session_id;
    }
    depth
}

fn resolve_parent_and_workspace(
    state: &AppState,
    parent_session_id: Option<&str>,
    cwd_override: Option<&str>,
) -> Result<(String, String, Option<String>, String, u32), DelegationError> {
    let resolved_override = if let Some(raw) = cwd_override.map(str::trim).filter(|s| !s.is_empty())
    {
        let p = PathBuf::from(expand_tilde(raw));
        if !p.is_dir() {
            return Err(DelegationError::BadRequest(format!(
                "Working directory does not exist: {}",
                p.display()
            )));
        }
        Some(normalize_path(&p))
    } else {
        None
    };

    if let Some(pid) = parent_session_id.map(str::trim).filter(|s| !s.is_empty()) {
        let parent = state
            .db
            .get_session(pid)
            .map_err(|e| DelegationError::Internal(e.to_string()))?
            .ok_or_else(|| DelegationError::NotFound(format!("Parent session {pid} not found")))?;
        let depth = compute_session_depth(state, Some(pid));
        let cwd = resolved_override.unwrap_or_else(|| parent.cwd.clone());
        return Ok((
            parent.project_id,
            cwd,
            Some(parent.id),
            parent.title,
            depth,
        ));
    }

    // Standalone CLI invocation (no $ELIV_SESSION_ID): match --cwd against registered projects.
    let cwd = resolved_override.ok_or_else(|| {
        DelegationError::BadRequest(
            "ELIV_SESSION_ID is not set — pass --cwd <dir> inside a registered project or run from an ELIV session".to_string(),
        )
    })?;
    let projects = state
        .db
        .list_projects(false)
        .map_err(|e| DelegationError::Internal(e.to_string()))?;
    let best = projects
        .into_iter()
        .filter(|proj| path_is_inside(&cwd, &proj.root_path))
        .max_by_key(|proj| proj.root_path.len())
        .ok_or_else(|| {
            DelegationError::BadRequest(format!(
                "Directory '{cwd}' is not inside any registered ELIV project"
            ))
        })?;
    Ok((best.id, cwd, None, "CLI".to_string(), 0))
}

fn path_is_inside(candidate: &str, root: &str) -> bool {
    let c = candidate.replace('\\', "/");
    let r = root.replace('\\', "/").trim_end_matches('/').to_string();
    #[cfg(windows)]
    let (c, r) = (c.to_ascii_lowercase(), r.to_ascii_lowercase());
    c == r || c.starts_with(&format!("{r}/"))
}
