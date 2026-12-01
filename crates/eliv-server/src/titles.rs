//! Automatic session title sync from native harness signals (`claude`, `agy`, `pi`) and live prompts.
//!
//! All updates flow atomically through [`eliv_core::Db::apply_session_title`], which enforces
//! [`TitleOrigin`] precedence and a strict `TitleSource::User` lock so manually renamed sessions are
//! never overwritten. Structured to stay harness-agnostic behind `HarnessProvider::probe_native_title`
//! and to accommodate future stateless re-titler profiles cleanly.

use crate::state::AppState;
use eliv_core::config::ProfileConfig;
use eliv_core::titles::{TitleOrigin, clean_native_title, extract_live_prompt_title};
use eliv_core::transcript::TranscriptDocument;
use eliv_core::types::{HarnessKind, ServerEvent, SessionRecord, SessionStatus, TitleSource};
use eliv_core::{SessionTitleMeta, TitleApplyResult};
use eliv_providers::{NativeTitleProbe, NormalizedHookEvent, TitleCursor};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

/// Delay after a turn begins before probing for early mid-turn native summaries (e.g. Claude `ai-title`,
/// Antigravity `conversation_summaries.title`) when the session still has only a placeholder or raw prompt.
const EARLY_PROBE_DELAY: Duration = Duration::from_secs(4);
/// Delay after `Stop` / `agent_settled` or PTY exit so the harness finishes flushing transcript/DB writes.
const STOP_PROBE_DELAY: Duration = Duration::from_millis(1500);
/// Sessions scanned per blocking task during startup sweeps so hooks and HTTP never stall.
const SWEEP_BATCH: usize = 16;
/// Above this many updated sessions in one sweep, clients refresh the full list instead of taking N upserts.
const UPSERT_LIMIT: usize = 20;

/// Applies immediate hook title signals (live Pi session names, first substantive prompt) and schedules
/// coalesced background probes for file/DB-backed native titles. Returns the updated session record if
/// `sessions.title` changed synchronously.
pub fn on_hook(
    state: &Arc<AppState>,
    session: &SessionRecord,
    norm: &NormalizedHookEvent,
    next_status: Option<SessionStatus>,
) -> Option<SessionRecord> {
    if session.title_source == TitleSource::User {
        return None;
    }

    let mut current = session.clone();
    let mut updated_sync = false;

    if let Some(native) = &norm.native_title
        && let Some(clean) = clean_native_title(&native.title)
        && let Ok(TitleApplyResult::Updated(rec)) = state.db.apply_session_title(
            &current.id,
            &clean,
            native.kind.to_origin(),
            None,
            false,
        )
    {
        current = rec;
        updated_sync = true;
    }

    if let Some(raw_prompt) = norm.prompt_text.as_deref()
        && let Some(clean) = extract_live_prompt_title(raw_prompt)
        && let Ok(TitleApplyResult::Updated(rec)) = state.db.apply_session_title(
            &current.id,
            &clean,
            TitleOrigin::Prompt,
            Some((0, 0)),
            false,
        )
    {
        current = rec;
        updated_sync = true;
    }

    if current.harness != HarnessKind::Shell && current.title_source != TitleSource::User {
        if norm.refresh_git
            || next_status == Some(SessionStatus::Idle)
            || is_rename_command(norm.prompt_text.as_deref())
        {
            schedule_probe(state, current.id.clone(), STOP_PROBE_DELAY, true);
        } else if next_status == Some(SessionStatus::Working)
            && needs_early_native_probe(state, &current)
        {
            schedule_probe(state, current.id.clone(), EARLY_PROBE_DELAY, false);
        }
    }

    updated_sync.then_some(current)
}

/// Opportunistically applies a native title or first substantive prompt already parsed in a loaded
/// `TranscriptDocument` (zero extra disk I/O).
pub fn on_transcript_loaded(
    state: &AppState,
    session: &SessionRecord,
    doc: &TranscriptDocument,
) -> Option<SessionRecord> {
    if session.title_source == TitleSource::User {
        return None;
    }

    if let Some(raw_suggested) = doc.suggested_title.as_deref()
        && let Some(clean) = clean_native_title(raw_suggested)
    {
        let origin = if doc.suggested_title_is_custom {
            TitleOrigin::NativeCustom
        } else {
            TitleOrigin::NativeAuto
        };
        if let Ok(TitleApplyResult::Updated(rec)) =
            state.db.apply_session_title(&session.id, &clean, origin, None, false)
        {
            return Some(rec);
        }
    }

    let first_user = doc.items.iter().find_map(|item| {
        if item.role != eliv_core::TranscriptRole::User {
            return None;
        }
        item.blocks.iter().find_map(|b| match b {
            eliv_core::TranscriptBlock::Text { text } => extract_live_prompt_title(text),
            _ => None,
        })
    })?;

    match state
        .db
        .apply_session_title(&session.id, &first_user, TitleOrigin::Prompt, None, false)
    {
        Ok(TitleApplyResult::Updated(rec)) => Some(rec),
        _ => None,
    }
}

/// Schedules a quick post-exit probe so an in-harness `/rename` run while idle before quitting is picked up.
pub fn on_session_exit(state: &Arc<AppState>, session_id: &str) {
    let Ok(Some(session)) = state.db.get_session(session_id) else {
        return;
    };
    if session.title_source != TitleSource::User && session.harness != HarnessKind::Shell {
        schedule_probe(state, session.id, STOP_PROBE_DELAY, true);
    }
}

/// Clears any pending probe tracking for deleted sessions.
pub fn forget_sessions(state: &AppState, ids: &[String]) {
    let mut map = state
        .title_probe_gen
        .lock()
        .expect("title probe mutex poisoned");
    for id in ids {
        map.remove(id);
    }
}

/// Cursor-cached, batched background sweep across existing `Auto` sessions on daemon startup.
/// Skips `User`-locked sessions and shells immediately, batches DB-backed providers (such as Antigravity)
/// so each `conversation_summaries.db` opens once per batch, and skips unchanged transcript files via `stat`.
pub fn spawn_startup_sweep(state: &Arc<AppState>) {
    let state = Arc::clone(state);
    tokio::spawn(async move {
        let sessions: Vec<SessionRecord> = state
            .db
            .list_sessions(None)
            .unwrap_or_default()
            .into_iter()
            .filter(|s| s.title_source != TitleSource::User && s.harness != HarnessKind::Shell)
            .collect();
        if !sessions.is_empty() {
            scan_sessions(&state, sessions, true).await;
        }
    });
}

fn is_rename_command(prompt: Option<&str>) -> bool {
    let Some(first) = prompt.and_then(|s| s.split_whitespace().next()) else {
        return false;
    };
    first.eq_ignore_ascii_case("/rename") || first.eq_ignore_ascii_case("/name")
}

fn needs_early_native_probe(state: &AppState, session: &SessionRecord) -> bool {
    let origin = state
        .db
        .get_session_title_meta(&session.id)
        .ok()
        .flatten()
        .map(|m| m.origin)
        .unwrap_or_else(|| TitleOrigin::infer(&session.title, session.title_source));
    matches!(origin, TitleOrigin::Default | TitleOrigin::Prompt)
}

fn schedule_probe(state: &Arc<AppState>, session_id: String, delay: Duration, replace_existing: bool) {
    let generation = {
        let mut map = state
            .title_probe_gen
            .lock()
            .expect("title probe mutex poisoned");
        if !replace_existing && map.contains_key(&session_id) {
            return;
        }
        let next = map.get(&session_id).copied().unwrap_or(0).wrapping_add(1);
        map.insert(session_id.clone(), next);
        next
    };
    let state = Arc::clone(state);
    tokio::spawn(async move {
        tokio::time::sleep(delay).await;
        let is_latest = {
            let mut map = state
                .title_probe_gen
                .lock()
                .expect("title probe mutex poisoned");
            if map.get(&session_id).copied() == Some(generation) {
                map.remove(&session_id);
                true
            } else {
                false
            }
        };
        if !is_latest {
            return;
        }
        if let Ok(Some(session)) = state.db.get_session(&session_id)
            && session.title_source != TitleSource::User
            && session.harness != HarnessKind::Shell
        {
            scan_sessions(&state, vec![session], false).await;
        }
    });
}

struct ProbeJob {
    session: SessionRecord,
    profile: Option<ProfileConfig>,
    cursor: Option<TitleCursor>,
}

async fn scan_sessions(state: &Arc<AppState>, sessions: Vec<SessionRecord>, use_cursor_cache: bool) {
    let known: std::collections::HashMap<String, SessionTitleMeta> = if use_cursor_cache {
        state.db.list_session_titles().unwrap_or_default()
    } else {
        std::collections::HashMap::new()
    };

    // Group by harness so DB-backed providers (Agy) batch lookups per SQLite file.
    let mut by_harness: BTreeMap<HarnessKind, Vec<SessionRecord>> = BTreeMap::new();
    for session in sessions {
        if session.title_source == TitleSource::User || session.harness == HarnessKind::Shell {
            continue;
        }
        by_harness.entry(session.harness).or_default().push(session);
    }

    let mut changed_ids = Vec::new();
    for (harness, list) in by_harness {
        for batch in list.chunks(SWEEP_BATCH) {
            let jobs: Vec<ProbeJob> = batch
                .iter()
                .map(|s| {
                    let cursor = if use_cursor_cache {
                        known
                            .get(&s.id)
                            .filter(|m| m.file_len > 0 || m.mtime_ms > 0)
                            .map(|m| TitleCursor {
                                file_len: m.file_len,
                                mtime_ms: m.mtime_ms,
                            })
                    } else {
                        None
                    };
                    ProbeJob {
                        profile: state.profile_config(&s.profile_name),
                        cursor,
                        session: s.clone(),
                    }
                })
                .collect();

            let probed: Vec<(String, NativeTitleProbe)> = tokio::task::spawn_blocking(move || {
                let provider = eliv_providers::provider_for(harness);
                let refs: Vec<(&SessionRecord, Option<&ProfileConfig>, Option<TitleCursor>)> = jobs
                    .iter()
                    .map(|j| (&j.session, j.profile.as_ref(), j.cursor))
                    .collect();
                let results = provider.probe_native_titles_batch(&refs);
                jobs.into_iter()
                    .zip(results)
                    .filter_map(|(job, probe)| Some((job.session.id, probe?)))
                    .collect()
            })
            .await
            .unwrap_or_default();

            for (session_id, probe) in probed {
                let cursor = (probe.cursor.file_len, probe.cursor.mtime_ms);
                if let Some(native) = probe.title {
                    if let Ok(TitleApplyResult::Updated(_)) = state.db.apply_session_title(
                        &session_id,
                        &native.title,
                        native.kind.to_origin(),
                        Some(cursor),
                        false,
                    ) {
                        changed_ids.push(session_id);
                    }
                } else {
                    let _ = state
                        .db
                        .set_session_title_cursor(&session_id, cursor.0, cursor.1);
                }
            }
        }
    }

    if changed_ids.len() > UPSERT_LIMIT {
        state.broadcast(ServerEvent::SessionsRefresh);
        return;
    }
    for session_id in changed_ids {
        if let Ok(Some(record)) = state.db.get_session(&session_id) {
            state.broadcast(ServerEvent::SessionUpsert {
                session: state.session_view(record),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eliv_core::config::{ElivConfig, normalize_path};
    use eliv_core::db::{Db, NewSession};
    use eliv_core::git::GitSnapshot;
    use eliv_core::types::{SessionKind, SessionStatus};
    use eliv_pty::PtyManager;
    use serde_json::json;

    fn test_state() -> (Arc<AppState>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "eliv-titles-test-{}",
            ulid::Ulid::new().to_string().to_lowercase()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Db::open_in_memory().unwrap();
        for (name, harness) in [
            ("claude", HarnessKind::Claude),
            ("agy", HarnessKind::Agy),
            ("pi", HarnessKind::Pi),
        ] {
            db.create_profile(name, &ProfileConfig::starter_for(harness))
                .unwrap();
        }
        db.upsert_project("p1", "proj", &normalize_path(&dir), None)
            .unwrap();
        let state = Arc::new(AppState::new(
            ElivConfig::default(),
            dir.join("config.toml"),
            dir.join("data"),
            None,
            db,
            PtyManager::new(1024),
            "http://127.0.0.1:7420".to_string(),
        ));
        (state, dir)
    }

    #[tokio::test]
    async fn hook_skips_noise_upgrades_from_native_sweep_and_never_overwrites_user() {
        let (state, dir) = test_state();
        let tr = dir.join("cl-1.jsonl");
        std::fs::write(
            &tr,
            format!(
                "{}\n{}\n",
                json!({"type": "user", "message": {"role": "user", "content": "hi"}}),
                json!({"type": "ai-title", "aiTitle": "Auto session naming"})
            ),
        )
        .unwrap();

        let make = |id: &str, title: &str, source: TitleSource| {
            state
                .db
                .create_session(NewSession {
                    id,
                    project_id: "p1",
                    profile_name: "claude",
                    harness: HarnessKind::Claude,
                    kind: SessionKind::Interactive,
                    parent_session_id: None,
                    title,
                    title_source: source,
                    status: SessionStatus::Idle,
                    cwd: &normalize_path(&dir),
                    native_session_id: Some("cl-1"),
                    transcript_path: Some(&normalize_path(&tr)),
                    git: GitSnapshot::default(),
                    created_at: None,
                    last_activity_at: None,
                })
                .unwrap()
        };

        let s_auto = make("s-auto", "Claude session", TitleSource::Auto);
        let s_user = make("s-user", "User pinned name", TitleSource::User);

        // Slash command and trivial greeting leave auto session at Default.
        let slash = NormalizedHookEvent {
            prompt_text: Some("/model opus".to_string()),
            ..NormalizedHookEvent::default()
        };
        assert!(on_hook(&state, &s_auto, &slash, Some(SessionStatus::Working)).is_none());
        let hi = NormalizedHookEvent {
            prompt_text: Some("hi!".to_string()),
            ..NormalizedHookEvent::default()
        };
        assert!(on_hook(&state, &s_auto, &hi, Some(SessionStatus::Working)).is_none());
        assert_eq!(state.db.get_session("s-auto").unwrap().unwrap().title, "Claude session");

        // First substantive prompt seeds Prompt title.
        let real = NormalizedHookEvent {
            prompt_text: Some("## Investigate timeout bug".to_string()),
            ..NormalizedHookEvent::default()
        };
        let seeded = on_hook(&state, &s_auto, &real, Some(SessionStatus::Working)).expect("seeded");
        assert_eq!(seeded.title, "Investigate timeout bug");

        // Sweep upgrades Auto session to Claude's ai-title while leaving User session untouched.
        scan_sessions(&state, vec![seeded, s_user], true).await;
        assert_eq!(
            state.db.get_session("s-auto").unwrap().unwrap().title,
            "Auto session naming"
        );
        assert_eq!(
            state.db.get_session("s-user").unwrap().unwrap().title,
            "User pinned name"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
