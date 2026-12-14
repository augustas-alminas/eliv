//! Which sessions end in a compaction (`SessionView.compacted_at`).
//!
//! A provider says where its harness compacted by emitting `TranscriptBlock::Compaction` from its transcript parser;
//! nothing here knows a harness's format. The transcript is the truth, and only its tail is read, because "compacted"
//! asks what happened last. Hooks move the state ahead of the file so a card changes at once.

use crate::state::AppState;
use eliv_core::config::ProfileConfig;
use eliv_core::db::SessionCompaction;
use eliv_core::types::{HarnessKind, ServerEvent, SessionRecord, SessionStatus, now_ms};
use eliv_core::{CompactionTail, compaction_tail};
use eliv_providers::NormalizedHookEvent;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// A compaction is a few entries from the end of the file; larger reads only follow big trailing attachments.
const TAIL_START_BYTES: u64 = 256 * 1024;
const TAIL_MAX_BYTES: u64 = 16 * 1024 * 1024;
/// Sessions read per blocking task in a sweep, so a sweep never holds a blocking thread for long.
const SWEEP_BATCH: usize = 16;
/// How long after a hook the transcript is read: the harness writes its last entries around the hook.
const HOOK_READ_DELAY: Duration = Duration::from_millis(1500);
/// Past this many changed sessions, clients reload the list instead of taking one event per session.
const UPSERT_LIMIT: usize = 20;

/// Applies a hook to the session's compaction state. Returns whether its view changed.
pub fn on_hook(
    state: &Arc<AppState>,
    session: &SessionRecord,
    norm: &NormalizedHookEvent,
    was_working: bool,
    next_status: Option<SessionStatus>,
) -> bool {
    match next_status {
        // A prompt, or anything else that starts work, continues the session.
        Some(SessionStatus::Working) => set_from_hook(state, &session.id, None),
        // An automatic compaction in the middle of a turn is not where the session ends: the turn's end decides.
        _ if norm.compacted => !was_working && set_from_hook(state, &session.id, Some(now_ms())),
        Some(SessionStatus::Idle) => {
            spawn_session_scan(state, session.id.clone());
            false
        }
        _ => false,
    }
}

/// Reads every session whose transcript changed since it was last read (all of them the first time).
pub fn spawn_sweep(state: &Arc<AppState>) {
    let state = Arc::clone(state);
    tokio::spawn(async move {
        let sessions = state.db.list_sessions(None).unwrap_or_default();
        scan_sessions(&state, sessions).await;
    });
}

fn spawn_session_scan(state: &Arc<AppState>, session_id: String) {
    let state = Arc::clone(state);
    tokio::spawn(async move {
        tokio::time::sleep(HOOK_READ_DELAY).await;
        if let Ok(Some(session)) = state.db.get_session(&session_id) {
            scan_sessions(&state, vec![session]).await;
        }
    });
}

async fn scan_sessions(state: &Arc<AppState>, sessions: Vec<SessionRecord>) {
    let mut changed_ids = Vec::new();
    for batch in sessions.chunks(SWEEP_BATCH) {
        let jobs: Vec<ScanJob> = batch
            .iter()
            .filter(|s| s.harness != HarnessKind::Shell)
            .map(|s| ScanJob {
                profile: state.profile_config(&s.profile_name),
                known: state.compaction_of(&s.id),
                session: s.clone(),
            })
            .collect();
        let scanned = tokio::task::spawn_blocking(move || {
            jobs.into_iter()
                .filter_map(|job| Some((job.session.id.clone(), scan_session(&job)?)))
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
        for (session_id, found) in scanned {
            if store(state, &session_id, found) {
                changed_ids.push(session_id);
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

struct ScanJob {
    session: SessionRecord,
    profile: Option<ProfileConfig>,
    known: Option<SessionCompaction>,
}

/// `None` when the session has no transcript, or it has not changed since it was last read.
fn scan_session(job: &ScanJob) -> Option<SessionCompaction> {
    let path = eliv_providers::resolve_transcript_path(&job.session, job.profile.as_ref())?;
    let (file_len, mtime_ms) = crate::pulls::file_cursor(&path)?;
    if job
        .known
        .is_some_and(|k| k.file_len == file_len && k.mtime_ms == mtime_ms)
    {
        return None;
    }
    let len = u64::try_from(file_len).unwrap_or(0);
    let compacted_at = match read_tail(job.session.harness, &job.session.id, &path, len) {
        CompactionTail::Compacted { timestamp } => Some(
            timestamp
                .as_deref()
                .and_then(crate::pulls::parse_iso_utc_ms)
                .unwrap_or(mtime_ms),
        ),
        CompactionTail::Continued | CompactionTail::Unknown => None,
    };
    Some(SessionCompaction {
        compacted_at,
        file_len,
        mtime_ms,
    })
}

/// Parses the transcript's last lines through its provider, widening the read until they say how the session ended.
fn read_tail(harness: HarnessKind, session_id: &str, path: &Path, file_len: u64) -> CompactionTail {
    let mut want = TAIL_START_BYTES;
    loop {
        let start = file_len.saturating_sub(want);
        let Some(lines) = read_lines_from(path, start, want) else {
            return CompactionTail::Unknown;
        };
        let doc = eliv_providers::provider_for(harness).parse_transcript_lines(session_id, None, &lines);
        let tail = compaction_tail(&doc.items);
        if tail != CompactionTail::Unknown || start == 0 || want >= TAIL_MAX_BYTES {
            return tail;
        }
        want *= 4;
    }
}

pub(crate) fn read_lines_from(path: &Path, start: u64, max_bytes: u64) -> Option<Vec<String>> {
    let mut file = File::open(path).ok()?;
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.take(max_bytes).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let mut lines = text.lines();
    if start > 0 {
        // The read began inside a line.
        lines.next();
    }
    Some(lines.map(String::from).collect())
}

/// Stores what the transcript says. Returns whether the session's `compacted_at` changed.
fn store(state: &AppState, session_id: &str, found: SessionCompaction) -> bool {
    let before = state
        .compactions
        .lock()
        .expect("compactions mutex poisoned")
        .insert(session_id.to_string(), found);
    let _ = state.db.set_session_compaction(session_id, found);
    before.and_then(|c| c.compacted_at) != found.compacted_at
}

/// Sets or clears the state ahead of the transcript. A session that is not compacted and stays so costs nothing,
/// since this runs on every prompt.
fn set_from_hook(state: &AppState, session_id: &str, compacted_at: Option<i64>) -> bool {
    {
        let mut map = state.compactions.lock().expect("compactions mutex poisoned");
        let before = map.get(session_id).and_then(|c| c.compacted_at);
        if before.is_none() && compacted_at.is_none() {
            return false;
        }
        // A zeroed cursor makes the next read check this against what the harness wrote.
        map.insert(
            session_id.to_string(),
            SessionCompaction {
                compacted_at,
                file_len: 0,
                mtime_ms: 0,
            },
        );
    }
    let _ = state.db.set_session_compacted_at(session_id, compacted_at);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_file(name: &str, content: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "eliv-compaction-{}",
            ulid::Ulid::new().to_string().to_lowercase()
        ));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let path = dir.join(name);
        File::create(&path)
            .and_then(|mut f| f.write_all(content.as_bytes()))
            .expect("write");
        path
    }

    fn tail_of(harness: HarnessKind, content: &str) -> CompactionTail {
        let path = temp_file("t.jsonl", content);
        let len = std::fs::metadata(&path).expect("meta").len();
        let tail = read_tail(harness, "s1", &path, len);
        let _ = std::fs::remove_dir_all(path.parent().expect("dir"));
        tail
    }

    const CLAUDE_BOUNDARY: &str = r#"{"type":"system","subtype":"compact_boundary","timestamp":"2026-05-10T10:00:00.250Z","compactMetadata":{"trigger":"manual","preTokens":120000,"postTokens":12000}}"#;
    const CLAUDE_SUMMARY: &str = r#"{"type":"user","isCompactSummary":true,"timestamp":"2026-05-10T10:00:00.250Z","message":{"role":"user","content":"This session is being continued."}}"#;
    const CLAUDE_COMMAND: &str = r#"{"type":"user","timestamp":"2026-05-10T09:59:00.100Z","message":{"role":"user","content":"<command-name>/compact</command-name>\n<command-message>compact</command-message>\n<command-args></command-args>"}}"#;
    const CLAUDE_STDOUT: &str = r#"{"type":"user","timestamp":"2026-05-10T10:00:00.250Z","message":{"role":"user","content":"<local-command-stdout>\u001b[2mCompacted (ctrl+o to see full summary)\u001b[22m</local-command-stdout>"}}"#;

    #[test]
    fn a_claude_transcript_that_ends_in_compact_is_compacted_until_the_next_prompt() {
        let prompt = r#"{"type":"user","timestamp":"2026-05-10T09:00:00Z","message":{"role":"user","content":"do it"}}"#;
        let reply = r#"{"type":"assistant","timestamp":"2026-05-10T09:00:05Z","message":{"role":"assistant","content":[{"type":"text","text":"done"}]}}"#;
        let attachment = r#"{"type":"attachment","attachment":{"type":"hook_success","hookName":"SessionStart:compact"}}"#;
        let ended = [prompt, reply, CLAUDE_BOUNDARY, CLAUDE_SUMMARY, CLAUDE_COMMAND, CLAUDE_STDOUT, attachment].join("\n");
        assert_eq!(
            tail_of(HarnessKind::Claude, &ended),
            CompactionTail::Compacted {
                timestamp: Some("2026-05-10T10:00:00.250Z".to_string())
            }
        );

        let next = r#"{"type":"user","timestamp":"2026-05-11T08:00:00Z","message":{"role":"user","content":"carry on"}}"#;
        assert_eq!(
            tail_of(HarnessKind::Claude, &format!("{ended}\n{next}")),
            CompactionTail::Continued
        );
    }

    #[test]
    fn the_read_widens_past_trailing_entries_that_say_nothing() {
        // More than the first read's worth of attachments after the boundary.
        let filler = format!(r#"{{"type":"attachment","attachment":{{"content":"{}"}}}}"#, "x".repeat(4096));
        let mut content = format!("{CLAUDE_BOUNDARY}\n{CLAUDE_SUMMARY}\n");
        for _ in 0..(TAIL_START_BYTES as usize / 4096 + 8) {
            content.push_str(&filler);
            content.push('\n');
        }
        assert!(matches!(
            tail_of(HarnessKind::Claude, &content),
            CompactionTail::Compacted { .. }
        ));
    }

    #[test]
    fn an_agy_checkpoint_and_a_pi_compaction_entry_are_compactions() {
        let agy = [
            r#"{"step_index":15,"source":"MODEL","type":"PLANNER_RESPONSE","created_at":"2026-05-11T06:00:00Z","content":"answer"}"#,
            r#"{"step_index":16,"source":"USER_EXPLICIT","type":"USER_INPUT","created_at":"2026-05-11T06:02:00Z","content":"<USER_REQUEST>\n/compact\n</USER_REQUEST>"}"#,
            r##"{"step_index":17,"source":"SYSTEM","type":"CHECKPOINT","created_at":"2026-05-11T06:02:00Z","content":"# Resuming from a compaction"}"##,
        ]
        .join("\n");
        assert_eq!(
            tail_of(HarnessKind::Agy, &agy),
            CompactionTail::Compacted {
                timestamp: Some("2026-05-11T06:02:00Z".to_string())
            }
        );

        let pi = [
            r#"{"type":"message","timestamp":"2026-05-11T06:00:00Z","message":{"role":"user","content":"hi"}}"#,
            r#"{"type":"compaction","timestamp":"2026-05-11T06:05:00Z","summary":"what happened","tokensBefore":90000}"#,
        ]
        .join("\n");
        assert_eq!(
            tail_of(HarnessKind::Pi, &pi),
            CompactionTail::Compacted {
                timestamp: Some("2026-05-11T06:05:00Z".to_string())
            }
        );
    }
}
