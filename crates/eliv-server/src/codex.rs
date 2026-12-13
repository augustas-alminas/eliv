//! Associate live Codex terminal signals with one local rollout. File and SQLite
//! probes run off the PTY reader and only on a title or lifecycle change.
use crate::state::AppState;
use eliv_core::{ServerEvent, SessionStatus, SpawnSpec, config::normalize_path};
use eliv_providers::{NormalizedHookEvent, codex};
use eliv_pty::Osc7501State;
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::watch;

pub(crate) struct Tracker {
    changes: watch::Sender<(Option<String>, u64)>,
}

impl Tracker {
    pub fn new(state: &Arc<AppState>, id: &str, spec: &SpawnSpec) -> Self {
        let (changes, mut rx) = watch::channel((None::<String>, 0));
        let state = Arc::clone(state);
        let id = id.to_owned();
        let home = spec
            .env
            .iter()
            .find(|(k, _)| {
                *k == "CODEX_HOME" || (cfg!(windows) && k.eq_ignore_ascii_case("CODEX_HOME"))
            })
            .map(|(_, path)| path.trim())
            .filter(|path| !path.is_empty())
            .map(|path| spec.cwd.join(path))
            .or_else(|| codex::home(None));
        let cwd = normalize_path(&spec.cwd);
        let mut linked = spec.assigned_native_id.is_some();
        let mut patch_offset = None;
        tokio::spawn(async move {
            if linked
                && let Ok(Some(session)) = state.db.get_session(&id)
                && let Some(path) = session.transcript_path
            {
                patch_offset = tokio::fs::metadata(path).await.ok().map(|m| m.len());
            }
            let mut refreshed = 0;
            while rx.changed().await.is_ok() {
                let (prefix, completed) = rx.borrow_and_update().clone();
                if !linked && let (Some(home), Some(prefix)) = (&home, &prefix) {
                    linked = link(&state, &id, home.clone(), prefix.clone(), cwd.clone()).await;
                }
                let Ok(Some(session)) = state.db.get_session(&id) else {
                    break;
                };
                if session.status == SessionStatus::Settled {
                    break;
                }
                let ended = refreshed != completed;
                let norm = NormalizedHookEvent {
                    refresh_git: ended,
                    ..Default::default()
                };
                crate::titles::on_hook(&state, &session, &norm, Some(session.status));
                if crate::compaction::on_hook(&state, &session, &norm, false, Some(session.status))
                {
                    state.broadcast(ServerEvent::SessionUpsert {
                        session: state.session_view(session.clone()),
                    });
                }
                if ended {
                    refreshed = completed;
                    if session.kind == eliv_core::SessionKind::Delegated
                        && session.status == SessionStatus::Error
                    {
                        // Terminal model errors can end a turn without a Stop hook.
                        let failure = NormalizedHookEvent {
                            turn_event: Some(eliv_providers::TurnHookEvent::TurnEnd {
                                last_assistant_message: None,
                                stop_hook_active: false,
                                error: Some(
                                    session
                                        .error_message
                                        .clone()
                                        .unwrap_or_else(|| "Codex turn failed".into()),
                                ),
                            }),
                            ..Default::default()
                        };
                        state
                            .delegations
                            .handle_hook(&state, &session, session.status, &failure)
                            .await;
                    }
                    if session.kind == eliv_core::SessionKind::Delegated
                        && session.status == SessionStatus::Idle
                    {
                        state.delegations.on_codex_done(&state, &session).await;
                    }
                    patch_offset = scan_patches(&state, session, patch_offset).await;
                    crate::routes::refresh_after_turn(&state, id.clone(), cwd.clone());
                }
            }
        });
        Self { changes }
    }

    pub fn title(&mut self, title: &str) {
        if let Some(prefix) = codex::thread_prefix(title) {
            self.changes.send_if_modified(|(current, _)| {
                if current.is_some() {
                    return false;
                }
                *current = Some(prefix.to_owned());
                true
            });
        }
    }

    pub fn on_status(&self, event: &eliv_pty::Osc7501Status, changed: bool) {
        if event.app.as_deref().is_some_and(|app| app != "codex") {
            return;
        }
        let state = event.state;
        // A completion may arrive when the session already reads idle.
        if !changed && !matches!(state, Osc7501State::Done | Osc7501State::Error) {
            return;
        }
        // Coalesce status bursts without losing a completion followed by idle.
        self.changes.send_modify(|(_, completed)| {
            if matches!(state, Osc7501State::Done | Osc7501State::Error) {
                *completed = completed.wrapping_add(1);
            }
        });
    }
}

async fn scan_patches(
    state: &Arc<AppState>,
    session: eliv_core::SessionRecord,
    offset: Option<u64>,
) -> Option<u64> {
    let host = state.clone();
    tokio::task::spawn_blocking(move || {
        let path = std::path::Path::new(session.transcript_path.as_deref()?);
        let (next, paths) = codex::new_patch_paths(path, offset.unwrap_or_default()).ok()?;
        for file in paths {
            crate::routes::record_touched_file(&host, &session, &file, Some("apply_patch"));
        }
        Some(next)
    })
    .await
    .ok()
    .flatten()
    .or(offset)
}

async fn link(state: &Arc<AppState>, id: &str, home: PathBuf, prefix: String, cwd: String) -> bool {
    let Ok(Some(initial)) = state.db.get_session(id) else {
        return false;
    };
    if initial.native_session_id.is_some() || initial.status == SessionStatus::Settled {
        return true;
    }
    // A fresh thread is announced before its first prompt is durable.
    for delay in [0, 250, 1000] {
        tokio::time::sleep(Duration::from_millis(delay)).await;
        let Ok(Some(before)) = state.db.get_session(id) else {
            return false;
        };
        if before.native_session_id.is_some() || before.status == SessionStatus::Settled {
            return true;
        }
        let (dir, key, root) = (home.clone(), prefix.clone(), cwd.clone());
        let Ok(Some((native, path, prompt))) =
            tokio::task::spawn_blocking(move || codex::match_rollout(&dir, &key, &root)).await
        else {
            continue;
        };
        let Ok(Some(current)) = state.db.get_session(id) else {
            return false;
        };
        if current.native_session_id.is_some() || current.status == SessionStatus::Settled {
            return true;
        }
        if let Ok(Some(session)) =
            state
                .db
                .update_session_native(id, Some(&native), Some(&normalize_path(&path)))
        {
            let norm = NormalizedHookEvent {
                prompt_text: prompt,
                ..Default::default()
            };
            let updated = crate::titles::on_hook(state, &session, &norm, None).unwrap_or(session);
            state.broadcast(ServerEvent::SessionUpsert {
                session: state.session_view(updated),
            });
            state.search.request_session(id);
            state.usage.request_session(id);
            return true;
        }
    }
    false
}
