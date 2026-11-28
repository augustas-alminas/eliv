//! Transcript search (`GET /api/search`): keeps `eliv_core::search`'s index up to date and answers queries.
//!
//! One worker thread owns the index's write connection and reads transcripts through their provider's parser, so a
//! harness needs nothing beyond `parse_transcript_lines` to be searchable. A session is read from where the index
//! last stopped (a byte offset), in bounded chunks: a large transcript is read once, and never held in memory whole.
//! Queries use a second connection, so they are answered while the first backfill is still running.

use crate::state::AppState;
use eliv_core::config::normalize_path;
use eliv_core::search::{IndexCursor, SearchHit, SearchIndex, index_rows, parse_query};
use eliv_core::types::{HarnessKind, SessionRecord};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing::warn;

/// Transcript bytes parsed and committed per step.
const CHUNK_BYTES: u64 = 8 * 1024 * 1024;
/// How long after a turn ends its transcript is read: the harness writes its last entries around the hook.
const TURN_END_DELAY: Duration = Duration::from_millis(1500);
/// Matches shown under each session in the results.
const HITS_PER_SESSION: usize = 3;
const DEFAULT_SESSIONS: usize = 30;
const MAX_SESSIONS: usize = 100;

enum Job {
    /// Read every session whose transcript grew since it was indexed, and drop deleted sessions.
    Sweep,
    Session { id: String, not_before: Instant },
    Forget(Vec<String>),
}

pub struct SearchService {
    path: PathBuf,
    jobs: Sender<Job>,
    inbox: Mutex<Option<Receiver<Job>>>,
    reader: Mutex<Option<SearchIndex>>,
    /// Sessions the running sweep has yet to look at; `0` when the index is up to date.
    pending: AtomicUsize,
}

impl SearchService {
    pub fn new(data_dir: &Path) -> Self {
        let (jobs, inbox) = channel();
        Self {
            path: data_dir.join("search.db"),
            jobs,
            inbox: Mutex::new(Some(inbox)),
            reader: Mutex::new(None),
            pending: AtomicUsize::new(0),
        }
    }

    pub fn request_sweep(&self) {
        let _ = self.jobs.send(Job::Sweep);
    }

    /// A turn just ended in this session: index what it added.
    pub fn request_session(&self, session_id: &str) {
        let _ = self.jobs.send(Job::Session {
            id: session_id.to_string(),
            not_before: Instant::now() + TURN_END_DELAY,
        });
    }

    pub fn forget(&self, session_ids: Vec<String>) {
        let _ = self.jobs.send(Job::Forget(session_ids));
    }

    fn with_reader<T>(&self, read: impl FnOnce(&SearchIndex) -> eliv_core::Result<T>) -> eliv_core::Result<T> {
        let mut guard = self.reader.lock().expect("search reader mutex poisoned");
        if guard.is_none() {
            *guard = Some(SearchIndex::open(&self.path)?);
        }
        read(guard.as_ref().expect("reader was just opened"))
    }
}

/// Starts the worker and its first sweep. Not called in tests, which index through [`index_file`].
pub fn spawn_indexer(state: &Arc<AppState>) {
    let Some(inbox) = state
        .search
        .inbox
        .lock()
        .expect("search inbox mutex poisoned")
        .take()
    else {
        return;
    };
    let worker_state = Arc::clone(state);
    let spawned = std::thread::Builder::new()
        .name("eliv-search-index".to_string())
        .spawn(move || run_worker(&worker_state, &inbox));
    match spawned {
        Ok(_) => state.search.request_sweep(),
        Err(err) => warn!(%err, "could not start the search indexer"),
    }
}

fn run_worker(state: &Arc<AppState>, inbox: &Receiver<Job>) {
    let mut index = match SearchIndex::open(&state.search.path) {
        Ok(index) => index,
        Err(err) => {
            warn!(%err, "transcript search is off: the index could not be opened");
            return;
        }
    };
    while let Ok(job) = inbox.recv() {
        match job {
            Job::Sweep => sweep(state, &mut index),
            Job::Session { id, not_before } => {
                std::thread::sleep(not_before.saturating_duration_since(Instant::now()));
                if let Ok(Some(session)) = state.db.get_session(&id) {
                    let known = index.cursor(&id).ok().flatten();
                    index_session(state, &mut index, &session, known);
                }
            }
            Job::Forget(ids) => {
                for id in ids {
                    let _ = index.forget(&id);
                }
            }
        }
    }
}

fn sweep(state: &Arc<AppState>, index: &mut SearchIndex) {
    // Newest first, so the sessions most likely to be searched for are findable first.
    let sessions = state.db.list_sessions(None).unwrap_or_default();
    let mut cursors = index.cursors().unwrap_or_default();
    let alive: HashSet<&str> = sessions.iter().map(|s| s.id.as_str()).collect();
    let gone: Vec<String> = cursors
        .keys()
        .filter(|id| !alive.contains(id.as_str()))
        .cloned()
        .collect();
    for id in gone {
        let _ = index.forget(&id);
    }
    state.search.pending.store(sessions.len(), Ordering::Relaxed);
    for (done, session) in sessions.iter().enumerate() {
        index_session(state, index, session, cursors.remove(&session.id));
        state
            .search
            .pending
            .store(sessions.len() - done - 1, Ordering::Relaxed);
    }
}

fn index_session(
    state: &Arc<AppState>,
    index: &mut SearchIndex,
    session: &SessionRecord,
    known: Option<IndexCursor>,
) {
    if session.harness == HarnessKind::Shell {
        return;
    }
    let profile = state.profile_config(&session.profile_name);
    let Some(path) = eliv_providers::resolve_transcript_path(session, profile.as_ref()) else {
        return;
    };
    if let Err(err) = index_file(index, session.harness, &session.id, &path, known) {
        warn!(session = %session.id, %err, "could not index a transcript");
    }
}

/// Indexes what a transcript gained since `known`. A file that shrank or moved is indexed again from the start.
/// Returns how many rows were added.
pub fn index_file(
    index: &mut SearchIndex,
    harness: HarnessKind,
    session_id: &str,
    path: &Path,
    known: Option<IndexCursor>,
) -> eliv_core::Result<usize> {
    let path_key = normalize_path(path);
    let file_len = std::fs::metadata(path)?.len();
    let mut cursor = match known {
        Some(cursor) if cursor.path == path_key && cursor.bytes <= file_len => cursor,
        Some(_) => {
            index.forget(session_id)?;
            IndexCursor {
                path: path_key,
                bytes: 0,
                lines: 0,
            }
        }
        None => IndexCursor {
            path: path_key,
            bytes: 0,
            lines: 0,
        },
    };
    if cursor.bytes == file_len {
        return Ok(0);
    }
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(cursor.bytes))?;
    let mut reader = BufReader::with_capacity(1024 * 1024, file);
    let provider = eliv_providers::provider_for(harness);
    let mut added = 0usize;
    loop {
        let (lines, consumed) = read_whole_lines(&mut reader, CHUNK_BYTES)?;
        if lines.is_empty() {
            return Ok(added);
        }
        let doc = provider.parse_transcript_lines(session_id, None, &lines);
        let rows = index_rows(&doc.items, usize::try_from(cursor.lines).unwrap_or(usize::MAX));
        cursor.bytes += consumed;
        cursor.lines += lines.len() as u64;
        index.append(session_id, &rows, &cursor)?;
        added += rows.len();
    }
}

/// Reads complete lines until `max_bytes` are consumed. A last line the harness has not finished writing is left
/// for the next read.
fn read_whole_lines(reader: &mut impl BufRead, max_bytes: u64) -> std::io::Result<(Vec<String>, u64)> {
    let mut lines = Vec::new();
    let mut consumed = 0u64;
    let mut buf = Vec::new();
    while consumed < max_bytes {
        buf.clear();
        let read = reader.read_until(b'\n', &mut buf)?;
        if read == 0 || buf.last() != Some(&b'\n') {
            break;
        }
        consumed += read as u64;
        lines.push(String::from_utf8_lossy(&buf).trim_end().to_string());
    }
    Ok((lines, consumed))
}

#[derive(Debug, Serialize)]
pub struct SearchSessionResult {
    pub session_id: String,
    pub hits: usize,
    pub matches: Vec<SearchHit>,
}

#[derive(Debug, Serialize)]
pub struct SearchResponse {
    /// The terms searched for; empty when nothing typed is long enough to match.
    pub terms: Vec<String>,
    pub total_hits: usize,
    pub total_sessions: usize,
    /// More rows matched than were read, so the totals are a lower bound.
    pub truncated: bool,
    /// Sessions the indexer has yet to look at, while it is catching up.
    pub indexing: usize,
    pub results: Vec<SearchSessionResult>,
}

/// Runs a query: every session with a matching row, most recently active first, each with its newest matches.
pub fn search(state: &AppState, query: &str, limit: Option<usize>) -> eliv_core::Result<SearchResponse> {
    let terms = parse_query(query);
    let indexing = state.search.pending.load(Ordering::Relaxed);
    if terms.is_empty() {
        return Ok(SearchResponse {
            terms,
            total_hits: 0,
            total_sessions: 0,
            truncated: false,
            indexing,
            results: Vec::new(),
        });
    }
    let last_active: HashMap<String, i64> = state
        .db
        .list_sessions(None)?
        .into_iter()
        .map(|s| (s.id, s.last_activity_at))
        .collect();
    state.search.with_reader(|index| {
        let (mut found, truncated) = index.find(&terms, HITS_PER_SESSION)?;
        // A session deleted since it was indexed is not a result.
        found.retain(|s| last_active.contains_key(&s.session_id));
        found.sort_by_key(|s| std::cmp::Reverse(last_active.get(&s.session_id).copied().unwrap_or(0)));
        let total_hits = found.iter().map(|s| s.hits).sum();
        let total_sessions = found.len();
        found.truncate(limit.unwrap_or(DEFAULT_SESSIONS).clamp(1, MAX_SESSIONS));

        let rowids: Vec<i64> = found
            .iter()
            .flat_map(|s| s.newest.iter().map(|(_, rowid)| *rowid))
            .collect();
        let mut hits = index.hits(&terms, &rowids)?.into_iter();
        let results = found
            .into_iter()
            .map(|s| SearchSessionResult {
                matches: hits.by_ref().take(s.newest.len()).collect(),
                session_id: s.session_id,
                hits: s.hits,
            })
            .collect();
        Ok(SearchResponse {
            terms,
            total_hits,
            total_sessions,
            truncated,
            indexing,
            results,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "eliv-search-{}",
            ulid::Ulid::new().to_string().to_lowercase()
        ));
        std::fs::create_dir_all(&dir).expect("mkdir");
        dir.join(name)
    }

    fn append(path: &Path, text: &str) {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut f| f.write_all(text.as_bytes()))
            .expect("append");
    }

    fn lines_found(index: &SearchIndex, query: &str) -> Vec<i64> {
        let (found, _) = index.find(&parse_query(query), 10).expect("find");
        let mut lines: Vec<i64> = found
            .iter()
            .flat_map(|s| s.newest.iter().map(|(line, _)| *line))
            .collect();
        lines.sort_unstable();
        lines
    }

    const PROMPT: &str = r#"{"type":"user","timestamp":"2026-05-10T10:00:00Z","message":{"role":"user","content":"check the timeout cap"}}"#;
    const NOISE: &str = r#"{"type":"file-history-snapshot","snapshot":{}}"#;
    const REPLY: &str = r#"{"type":"assistant","timestamp":"2026-05-10T10:00:05Z","message":{"role":"assistant","content":[{"type":"text","text":"The cap is enforced in the worker."},{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"rg RetryDelayCap"}}]}}"#;
    const LATER: &str = r#"{"type":"user","timestamp":"2026-05-11T08:00:00Z","message":{"role":"user","content":"now raise the cap"}}"#;

    #[test]
    fn a_transcript_is_indexed_once_and_only_its_new_lines_after_that() {
        let path = temp_path("t.jsonl");
        append(&path, &format!("{PROMPT}\n{NOISE}\n{REPLY}\n"));
        let mut index = SearchIndex::open_in_memory().expect("open");

        let added = index_file(&mut index, HarnessKind::Claude, "s1", &path, None).expect("index");
        assert_eq!(added, 3, "a prompt, a reply and its tool input");
        assert_eq!(lines_found(&index, "cap"), vec![0, 2, 2]);
        assert_eq!(lines_found(&index, "RetryDelay"), vec![2]);

        // Nothing new: nothing read.
        let cursor = index.cursor("s1").expect("cursor");
        assert_eq!(cursor.as_ref().map(|c| c.lines), Some(3));
        assert_eq!(
            index_file(&mut index, HarnessKind::Claude, "s1", &path, cursor).expect("again"),
            0
        );

        // A line the harness is still writing is left alone until it is whole.
        append(&path, &LATER[..40]);
        let cursor = index.cursor("s1").expect("cursor");
        assert_eq!(
            index_file(&mut index, HarnessKind::Claude, "s1", &path, cursor).expect("partial"),
            0
        );
        append(&path, &format!("{}\n", &LATER[40..]));
        let cursor = index.cursor("s1").expect("cursor");
        assert_eq!(
            index_file(&mut index, HarnessKind::Claude, "s1", &path, cursor).expect("tail"),
            1
        );
        // The new row carries its line in the whole file, not in the slice that was read.
        assert_eq!(lines_found(&index, "raise"), vec![3]);
        assert_eq!(lines_found(&index, "cap"), vec![0, 2, 2, 3]);
        let _ = std::fs::remove_dir_all(path.parent().expect("dir"));
    }

    #[test]
    fn a_transcript_that_was_replaced_is_indexed_again_from_the_start() {
        let path = temp_path("t.jsonl");
        append(&path, &format!("{PROMPT}\n{REPLY}\n"));
        let mut index = SearchIndex::open_in_memory().expect("open");
        index_file(&mut index, HarnessKind::Claude, "s1", &path, None).expect("index");

        std::fs::write(&path, format!("{LATER}\n")).expect("rewrite");
        let cursor = index.cursor("s1").expect("cursor");
        index_file(&mut index, HarnessKind::Claude, "s1", &path, cursor).expect("reindex");
        assert_eq!(lines_found(&index, "cap"), vec![0]);
        assert!(lines_found(&index, "worker").is_empty());
        let _ = std::fs::remove_dir_all(path.parent().expect("dir"));
    }

    #[test]
    fn lines_are_read_in_bounded_chunks_without_losing_any() {
        let text = "one\ntwo\nthree\nfour";
        let mut reader = std::io::Cursor::new(text.as_bytes());
        let (first, consumed) = read_whole_lines(&mut reader, 5).expect("read");
        assert_eq!((first, consumed), (vec!["one".to_string(), "two".to_string()], 8));
        let (second, consumed) = read_whole_lines(&mut reader, 5).expect("read");
        assert_eq!((second, consumed), (vec!["three".to_string()], 6));
    }
}
