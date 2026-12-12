//! Local-only token usage & estimated API-cost background indexer (`usage.db`) and HTTP handlers.
//!
//! Mirrors `search.rs`: one dedicated worker thread owns the write connection to `<data_dir>/usage.db`
//! and incrementally reads JSONL transcripts from saved byte offsets in bounded chunks, while HTTP
//! queries run off the async runtime (`spawn_blocking`) on a separate read connection.

use crate::routes::ApiError;
use crate::state::AppState;
use axum::Json;
use axum::extract::{Path, Query, State};
use eliv_core::config::{ProfileConfig, normalize_path};
use eliv_core::types::{HarnessKind, ServerEvent, SessionRecord, now_ms};
use eliv_core::usage::{
    ProfileDisplayMeta, SessionUsageSummary, UsageConfig, UsageConfigPatch, UsageFileCursor,
    UsageFileMeta, UsageFileWrite, UsageIndexerStatus, UsageQuery, UsageRange, UsageSource,
    UsageSourceFilter, UsageStore, UsageSummaryResponse, apply_usage_config_patch,
};
use eliv_core::usage_pricing::{PricingCatalogEntry, bundled_pricing_catalog};
use eliv_providers::usage::{
    AgySummaryCache, UsageTranscriptFile, discover_agy_session_subagents_cached,
    discover_agy_usage_files_cached, discover_claude_session_subagents,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path as FsPath, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing::warn;

/// Transcript bytes parsed and committed per step.
const CHUNK_BYTES: u64 = 8 * 1024 * 1024;
/// Debounce after a turn ends so the harness finishes flushing its JSONL log.
const TURN_END_DELAY: Duration = Duration::from_millis(1500);
/// Files untouched for at least this long may consume a trailing line without `\n`.
const SETTLED_EOF_MS: i64 = 5_000;

/// Maximum files batched into a single SQLite write transaction during a sweep.
const SWEEP_TX_MAX_FILES: usize = 64;
/// Maximum events batched into a single SQLite write transaction during a sweep.
const SWEEP_TX_MAX_EVENTS: usize = 2_000;
/// Minimum interval between intermediate `usage.updated` broadcasts during a long backfill sweep.
const SWEEP_PROGRESS_BROADCAST: Duration = Duration::from_secs(2);

/// TTL for cached summary responses when no new files were indexed.
const SUMMARY_CACHE_TTL: Duration = Duration::from_secs(30);
const SUMMARY_CACHE_MAX: usize = 24;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SummaryCacheKey {
    range: &'static str,
    source: &'static str,
    profile: Option<String>,
    tz_offset_mins: i32,
}

#[derive(Default)]
struct SummaryCache {
    epoch: u64,
    entries: HashMap<SummaryCacheKey, (Instant, UsageSummaryResponse)>,
}

enum Job {
    Sweep,
    Session { id: String, not_before: Instant },
}

pub struct UsageService {
    path: PathBuf,
    jobs: Sender<Job>,
    inbox: Mutex<Option<Receiver<Job>>>,
    reader: Mutex<Option<UsageStore>>,
    sweeping: AtomicBool,
    pending: AtomicUsize,
    last_sweep_at: AtomicI64,
    cache_epoch: AtomicU64,
    cache: Mutex<SummaryCache>,
}

impl UsageService {
    pub fn new(data_dir: &FsPath) -> Self {
        let (jobs, inbox) = channel();
        Self {
            path: data_dir.join("usage.db"),
            jobs,
            inbox: Mutex::new(Some(inbox)),
            reader: Mutex::new(None),
            sweeping: AtomicBool::new(false),
            pending: AtomicUsize::new(0),
            last_sweep_at: AtomicI64::new(0),
            cache_epoch: AtomicU64::new(1),
            cache: Mutex::new(SummaryCache::default()),
        }
    }

    pub fn invalidate_cache(&self) {
        self.cache_epoch.fetch_add(1, Ordering::Relaxed);
    }

    pub fn current_cache_epoch(&self) -> u64 {
        self.cache_epoch.load(Ordering::Relaxed)
    }

    fn get_cached(&self, key: &SummaryCacheKey) -> Option<UsageSummaryResponse> {
        if self.sweeping.load(Ordering::Relaxed) || self.pending.load(Ordering::Relaxed) > 0 {
            return None;
        }
        let epoch = self.cache_epoch.load(Ordering::Relaxed);
        let guard = self.cache.lock().expect("usage cache mutex poisoned");
        if guard.epoch != epoch {
            return None;
        }
        let (at, resp) = guard.entries.get(key)?;
        (at.elapsed() < SUMMARY_CACHE_TTL).then(|| resp.clone())
    }

    fn put_cached(
        &self,
        key: SummaryCacheKey,
        expected_epoch: u64,
        resp: &UsageSummaryResponse,
    ) {
        if resp.indexer.indexing {
            return;
        }
        if self.cache_epoch.load(Ordering::Relaxed) != expected_epoch {
            return;
        }
        let mut guard = self.cache.lock().expect("usage cache mutex poisoned");
        if self.cache_epoch.load(Ordering::Relaxed) != expected_epoch {
            return;
        }
        if guard.epoch != expected_epoch {
            guard.epoch = expected_epoch;
            guard.entries.clear();
        }
        if guard.entries.len() >= SUMMARY_CACHE_MAX && !guard.entries.contains_key(&key) {
            guard.entries.clear();
        }
        guard.entries.insert(key, (Instant::now(), resp.clone()));
    }

    pub fn request_sweep(&self) {
        let _ = self.jobs.send(Job::Sweep);
    }

    /// A turn just ended in this session: schedule an incremental scan of its transcript + subagents.
    pub fn request_session(&self, session_id: &str) {
        let _ = self.jobs.send(Job::Session {
            id: session_id.to_string(),
            not_before: Instant::now() + TURN_END_DELAY,
        });
    }

    fn with_reader<T>(
        &self,
        read: impl FnOnce(&UsageStore) -> eliv_core::Result<T>,
    ) -> eliv_core::Result<T> {
        let mut guard = self.reader.lock().expect("usage reader mutex poisoned");
        if guard.is_none() {
            *guard = Some(UsageStore::open(&self.path)?);
        }
        read(guard.as_ref().expect("usage reader was just opened"))
    }

    pub fn status(&self) -> UsageIndexerStatus {
        let indexed_files = self
            .with_reader(UsageStore::indexed_file_count)
            .unwrap_or(0);
        let sweep_ts = self.last_sweep_at.load(Ordering::Relaxed);
        let last_scanned_at = (sweep_ts > 0).then_some(sweep_ts);
        let pending_files = self.pending.load(Ordering::Relaxed);
        let indexing = self.sweeping.load(Ordering::Relaxed) || pending_files > 0;
        UsageIndexerStatus {
            indexing,
            pending_files,
            indexed_files,
            last_scanned_at,
        }
    }
}

/// Starts the background usage worker thread and schedules an initial startup sweep.
pub fn spawn_indexer(state: &Arc<AppState>) {
    let Some(inbox) = state
        .usage
        .inbox
        .lock()
        .expect("usage inbox mutex poisoned")
        .take()
    else {
        return;
    };
    let worker_state = Arc::clone(state);
    let spawned = std::thread::Builder::new()
        .name("eliv-usage-index".to_string())
        .spawn(move || run_worker(&worker_state, &inbox));
    match spawned {
        Ok(_) => state.usage.request_sweep(),
        Err(err) => warn!(%err, "could not start the usage indexer"),
    }
}

/// Drains queued back-to-back `Sweep` jobs and collects any interleaved `Session` jobs into
/// a local list (keeping each session's earliest `not_before`) without re-sending onto the
/// same channel.
fn coalesce_sweep_inbox(inbox: &Receiver<Job>) -> Vec<(String, Instant)> {
    let mut deferred_sessions: Vec<(String, Instant)> = Vec::new();
    let mut positions: HashMap<String, usize> = HashMap::new();
    while let Ok(next) = inbox.try_recv() {
        if let Job::Session { id, not_before } = next {
            if let Some(&idx) = positions.get(&id) {
                if not_before < deferred_sessions[idx].1 {
                    deferred_sessions[idx].1 = not_before;
                }
            } else {
                positions.insert(id.clone(), deferred_sessions.len());
                deferred_sessions.push((id, not_before));
            }
        }
    }
    deferred_sessions
}

fn handle_session_job(
    state: &Arc<AppState>,
    store: &mut UsageStore,
    id: &str,
    not_before: Instant,
) {
    std::thread::sleep(not_before.saturating_duration_since(Instant::now()));
    if let Ok(Some(session)) = state.db.get_session(id)
        && index_single_session(state, store, &session)
    {
        state.usage.invalidate_cache();
        state.broadcast(ServerEvent::UsageUpdated);
    }
}

fn run_worker(state: &Arc<AppState>, inbox: &Receiver<Job>) {
    let mut store = match UsageStore::open(&state.usage.path) {
        Ok(store) => store,
        Err(err) => {
            warn!(%err, "usage tracking is off: usage.db could not be opened");
            return;
        }
    };
    while let Ok(job) = inbox.recv() {
        match job {
            Job::Sweep => {
                let deferred_sessions = coalesce_sweep_inbox(inbox);
                let _changed = sweep(state, &mut store);
                state.usage.invalidate_cache();
                state.broadcast(ServerEvent::UsageUpdated);
                for (id, not_before) in deferred_sessions {
                    handle_session_job(state, &mut store, &id, not_before);
                }
            }
            Job::Session { id, not_before } => {
                handle_session_job(state, &mut store, &id, not_before);
            }
        }
    }
}

struct SweepJob {
    meta: UsageFileMeta,
    path: PathBuf,
    file_len: u64,
    mtime_ms: i64,
}

/// Runs a full incremental sweep of ELIV sessions plus opted-in external local directories.
/// Returns `true` when any events or attributions changed.
pub fn sweep(state: &Arc<AppState>, store: &mut UsageStore) -> bool {
    state.usage.sweeping.store(true, Ordering::Relaxed);
    let result = sweep_inner(state, store);
    state.usage.last_sweep_at.store(now_ms(), Ordering::Relaxed);
    state.usage.pending.store(0, Ordering::Relaxed);
    state.usage.sweeping.store(false, Ordering::Relaxed);
    result
}

fn sweep_inner(state: &Arc<AppState>, store: &mut UsageStore) -> bool {
    let config = state.db.get_usage_config().unwrap_or_default();
    let sessions = state.db.list_sessions(None).unwrap_or_default();
    let profiles = state.db.list_profiles().unwrap_or_default();
    let profile_map: HashMap<String, ProfileConfig> = profiles
        .iter()
        .map(|p| (p.name.clone(), p.config.clone()))
        .collect();

    // Map `(harness, native_session_id)` -> ELIV session so external discovery attributes
    // known sessions and their subagent files to their exact ELIV profile and session ID.
    let mut eliv_by_native: HashMap<(HarnessKind, String), (String, String)> = HashMap::new();
    for s in &sessions {
        if let Some(ref nat) = s.native_session_id {
            eliv_by_native
                .entry((s.harness, nat.clone()))
                .or_insert_with(|| (s.id.clone(), s.profile_name.clone()));
        }
    }

    let cursors = store.file_cursors().unwrap_or_default();
    let live_session_ids: HashSet<&str> = sessions.iter().map(|s| s.id.as_str()).collect();
    let mut agy_summaries = AgySummaryCache::default();
    let mut codex_children = eliv_providers::codex::ChildIndex::default();

    let mut seen_paths: HashSet<String> = HashSet::new();
    let mut jobs: Vec<SweepJob> = Vec::new();

    // 1) ELIV-tracked sessions (always indexed regardless of external log opt-in).
    for session in &sessions {
        if session.harness == HarnessKind::Shell {
            continue;
        }
        let profile = profile_map.get(&session.profile_name);
        collect_session_jobs(
            session,
            profile,
            &mut agy_summaries,
            &mut codex_children,
            &mut seen_paths,
            &mut jobs,
        );
    }

    // 2) Opted-in external local log directories per profile (deterministic profile order so
    //    profiles sharing a config dir never double-count the same files).
    let mut ordered_profiles: Vec<(String, ProfileConfig)> = profiles
        .into_iter()
        .filter(|p| p.config.harness != HarnessKind::Shell)
        .map(|p| (p.name, p.config))
        .collect();
    ordered_profiles.sort_by(|(a_name, a_cfg), (b_name, b_cfg)| {
        let a_default = a_name.eq_ignore_ascii_case(a_cfg.harness.as_str());
        let b_default = b_name.eq_ignore_ascii_case(b_cfg.harness.as_str());
        b_default.cmp(&a_default).then_with(|| a_name.cmp(b_name))
    });

    for (profile_name, profile_cfg) in ordered_profiles {
        if !config.allows_external_for(&profile_name) {
            continue;
        }
        let discovered = if profile_cfg.harness == HarnessKind::Agy {
            discover_agy_usage_files_cached(&profile_cfg, &mut agy_summaries)
        } else {
            eliv_providers::provider_for(profile_cfg.harness).discover_usage_files(&profile_cfg)
        };
        for file in discovered {
            let path_key = path_dedup_key(&file.path);
            if !seen_paths.insert(path_key) {
                continue;
            }
            let norm_path = normalize_path(&file.path);
            let matched = file
                .native_session_id
                .as_ref()
                .and_then(|nat| eliv_by_native.get(&(file.harness, nat.clone())));
            let existing_eliv = cursors.get(&norm_path).and_then(|c| {
                c.eliv_session_id
                    .as_deref()
                    .filter(|sid| live_session_ids.contains(sid))
                    .map(|sid| (sid.to_string(), c.profile_name.clone()))
            });
            let (eliv_session_id, effective_profile, source) = match matched {
                Some((sid, pname)) => (Some(sid.clone()), pname.clone(), UsageSource::Eliv),
                None => match existing_eliv {
                    // Never downgrade an already-attributed file (e.g. pre-`/clear` log) while
                    // its ELIV session still exists.
                    Some((sid, pname)) => (Some(sid), pname, UsageSource::Eliv),
                    None => (None, profile_name.clone(), UsageSource::External),
                },
            };
            jobs.push(SweepJob {
                meta: UsageFileMeta {
                    file_path: norm_path,
                    harness: file.harness,
                    config_dir: file.config_dir,
                    native_session_id: file.native_session_id,
                    eliv_session_id,
                    profile_name: effective_profile,
                    source,
                    title: file.title,
                    is_subagent: file.is_subagent,
                },
                path: file.path,
                file_len: file.file_len,
                mtime_ms: file.mtime_ms,
            });
        }
    }

    // Scan ELIV sessions first, then newest files first so recent 24h / 7d charts populate quickly.
    jobs.sort_by(|a, b| {
        (b.meta.source == UsageSource::Eliv)
            .cmp(&(a.meta.source == UsageSource::Eliv))
            .then_with(|| b.mtime_ms.cmp(&a.mtime_ms))
    });

    let total = jobs.len();
    state.usage.pending.store(total, Ordering::Relaxed);
    let mut changed = false;
    let mut staged: Vec<UsageFileWrite> = Vec::with_capacity(SWEEP_TX_MAX_FILES);
    let mut staged_events = 0usize;
    let mut last_broadcast = Instant::now();

    for (done, job) in jobs.into_iter().enumerate() {
        let known = cursors.get(&job.meta.file_path);
        match process_usage_file(store, &job, known, Some(&mut staged)) {
            Ok(did_change) => {
                changed |= did_change;
                staged_events = staged.iter().map(|b| b.events.len()).sum();
            }
            Err(err) => warn!(path = %job.meta.file_path, %err, "could not index usage file"),
        }
        if staged.len() >= SWEEP_TX_MAX_FILES || staged_events >= SWEEP_TX_MAX_EVENTS {
            if let Err(err) = store.upsert_file_batches(&staged) {
                warn!(%err, "could not commit usage batch");
            }
            staged.clear();
            staged_events = 0;
            if changed && last_broadcast.elapsed() >= SWEEP_PROGRESS_BROADCAST {
                state.usage.invalidate_cache();
                state.broadcast(ServerEvent::UsageUpdated);
                last_broadcast = Instant::now();
            }
        }
        state
            .usage
            .pending
            .store(total.saturating_sub(done + 1), Ordering::Relaxed);
    }

    if !staged.is_empty()
        && let Err(err) = store.upsert_file_batches(&staged)
    {
        warn!(%err, "could not commit final usage batch");
    }

    if let Some(days) = config.retention_days
        && let Ok(pruned) = store.prune_retention(days, now_ms())
        && pruned > 0
    {
        changed = true;
    }

    changed
}

fn index_single_session(
    state: &Arc<AppState>,
    store: &mut UsageStore,
    session: &SessionRecord,
) -> bool {
    if session.harness == HarnessKind::Shell {
        return false;
    }
    let profile = state.profile_config(&session.profile_name);
    let mut agy_summaries = AgySummaryCache::default();
    let mut codex_children = eliv_providers::codex::ChildIndex::default();
    let mut seen = HashSet::new();
    let mut jobs = Vec::new();
    collect_session_jobs(
        session,
        profile.as_ref(),
        &mut agy_summaries,
        &mut codex_children,
        &mut seen,
        &mut jobs,
    );
    let mut changed = false;
    for job in jobs {
        let known = store.file_cursor(&job.meta.file_path).ok().flatten();
        match process_usage_file(store, &job, known.as_ref(), None) {
            Ok(did_change) => changed |= did_change,
            Err(err) => warn!(session = %session.id, path = %job.meta.file_path, %err, "could not refresh session usage"),
        }
    }
    changed
}

fn collect_session_jobs(
    session: &SessionRecord,
    profile: Option<&ProfileConfig>,
    agy_summaries: &mut AgySummaryCache,
    codex_children: &mut eliv_providers::codex::ChildIndex,
    seen_paths: &mut HashSet<String>,
    jobs: &mut Vec<SweepJob>,
) {
    let provider = eliv_providers::provider_for(session.harness);
    let Some(main_path) = eliv_providers::resolve_transcript_path(session, profile) else {
        return;
    };
    let config_dir = profile
        .and_then(|p| provider.usage_config_dir(p))
        .map(|d| normalize_path(&d))
        .unwrap_or_else(|| {
            main_path
                .parent()
                .map(normalize_path)
                .unwrap_or_default()
        });
    if let Ok(meta) = std::fs::metadata(&main_path)
        && meta.len() >= 20
        && seen_paths.insert(path_dedup_key(&main_path))
    {
        let norm_path = normalize_path(&main_path);
        jobs.push(SweepJob {
            meta: UsageFileMeta {
                file_path: norm_path,
                harness: session.harness,
                config_dir: config_dir.clone(),
                native_session_id: session.native_session_id.clone(),
                eliv_session_id: Some(session.id.clone()),
                profile_name: session.profile_name.clone(),
                source: UsageSource::Eliv,
                title: Some(session.title.clone()),
                is_subagent: false,
            },
            path: main_path.clone(),
            file_len: meta.len(),
            mtime_ms: eliv_providers::import_util::file_mtime_ms(&meta),
        });
    }

    let subagent_files: Vec<UsageTranscriptFile> = match (session.harness, session.native_session_id.as_deref()) {
        (HarnessKind::Claude, Some(nat)) => {
            discover_claude_session_subagents(&main_path, nat, &config_dir)
        }
        (HarnessKind::Codex, Some(nat)) => {
            codex_children.for_session(FsPath::new(&config_dir), nat)
        }
        (HarnessKind::Agy, Some(nat)) => {
            discover_agy_session_subagents_cached(profile, nat, agy_summaries)
        }
        _ => Vec::new(),
    };
    for sub in subagent_files {
        if !seen_paths.insert(path_dedup_key(&sub.path)) {
            continue;
        }
        let norm_path = normalize_path(&sub.path);
        jobs.push(SweepJob {
            meta: UsageFileMeta {
                file_path: norm_path,
                harness: session.harness,
                config_dir: sub.config_dir,
                native_session_id: session.native_session_id.clone(),
                eliv_session_id: Some(session.id.clone()),
                profile_name: session.profile_name.clone(),
                source: UsageSource::Eliv,
                title: Some(session.title.clone()),
                is_subagent: true,
            },
            path: sub.path,
            file_len: sub.file_len,
            mtime_ms: sub.mtime_ms,
        });
    }
}

fn emit_file_write(
    store: &mut UsageStore,
    staged: &mut Option<&mut Vec<UsageFileWrite>>,
    write: UsageFileWrite,
) -> eliv_core::Result<()> {
    if let Some(queue) = staged.as_mut() {
        queue.push(write);
        Ok(())
    } else {
        store.upsert_file_batch(&write)
    }
}

fn process_usage_file(
    store: &mut UsageStore,
    job: &SweepJob,
    known: Option<&UsageFileCursor>,
    mut staged: Option<&mut Vec<UsageFileWrite>>,
) -> eliv_core::Result<bool> {
    let attribution_changed = known.is_some_and(|cursor| {
        cursor.profile_name != job.meta.profile_name
            || cursor.eliv_session_id != job.meta.eliv_session_id
            || cursor.source != job.meta.source
    });
    if let Some(cursor) = known
        && cursor.byte_offset == job.file_len
        && cursor.mtime_ms == job.mtime_ms
    {
        if attribution_changed {
            store.update_file_attribution(
                &job.meta.file_path,
                &job.meta.profile_name,
                job.meta.eliv_session_id.as_deref(),
                job.meta.source,
            )?;
            return Ok(true);
        }
        return Ok(false);
    }

    let (mut offset, mut line_count, mut reset_file) = match known {
        Some(cursor) if cursor.byte_offset <= job.file_len => {
            (cursor.byte_offset, cursor.line_count, false)
        }
        Some(_) => (0, 0, true),
        None => (0, 0, false),
    };

    let mut file = File::open(&job.path)?;
    let actual_len = file.metadata()?.len();
    if offset > actual_len {
        offset = 0;
        line_count = 0;
        reset_file = true;
    }
    let mut codex = (job.meta.harness == HarnessKind::Codex)
        .then(|| eliv_providers::codex::UsageParser::resume(&mut file, offset))
        .transpose()?;
    file.seek(SeekFrom::Start(offset))?;
    let buf_cap = actual_len
        .saturating_sub(offset)
        .clamp(4 * 1024, 256 * 1024) as usize;
    let mut reader = BufReader::with_capacity(buf_cap, file);
    let provider = eliv_providers::provider_for(job.meta.harness);
    let allow_unterminated = now_ms().saturating_sub(job.mtime_ms) >= SETTLED_EOF_MS;
    let mut wrote_any = false;

    loop {
        let (lines, consumed) = read_chunk_lines(&mut reader, CHUNK_BYTES, allow_unterminated)?;
        if lines.is_empty() {
            if !wrote_any && (attribution_changed || known.is_some_and(|c| c.mtime_ms != job.mtime_ms)) {
                emit_file_write(
                    store,
                    &mut staged,
                    UsageFileWrite {
                        meta: job.meta.clone(),
                        events: Vec::new(),
                        file_len: actual_len,
                        byte_offset: offset,
                        mtime_ms: job.mtime_ms,
                        line_count,
                        reset_file: false,
                    },
                )?;
                wrote_any |= attribution_changed;
            }
            return Ok(wrote_any);
        }
        let events = if let Some(parser) = &mut codex {
            parser.parse(&lines, line_count, job.meta.is_subagent, job.mtime_ms)
        } else {
            provider.parse_usage_lines(&lines, line_count, job.meta.is_subagent, job.mtime_ms)
        };
        offset += consumed;
        line_count += lines.len() as u64;
        wrote_any |= !events.is_empty() || attribution_changed;
        emit_file_write(
            store,
            &mut staged,
            UsageFileWrite {
                meta: job.meta.clone(),
                events,
                file_len: actual_len,
                byte_offset: offset,
                mtime_ms: job.mtime_ms,
                line_count,
                reset_file,
            },
        )?;
        reset_file = false;
    }
}

fn read_chunk_lines(
    reader: &mut impl BufRead,
    max_bytes: u64,
    allow_unterminated: bool,
) -> std::io::Result<(Vec<String>, u64)> {
    let mut lines = Vec::new();
    let mut consumed = 0u64;
    let mut buf = Vec::new();
    while consumed < max_bytes {
        buf.clear();
        let read = reader.read_until(b'\n', &mut buf)?;
        if read == 0 {
            break;
        }
        let has_newline = buf.last() == Some(&b'\n');
        if !has_newline && !allow_unterminated {
            break;
        }
        consumed += read as u64;
        // Skip allocating/copying huge non-usage lines (base64 images, tool outputs, thinking)
        // while preserving exact line indices for fallback event keys.
        let line = match std::str::from_utf8(&buf) {
            Ok(s)
                if s.contains("\"usage\"")
                    || s.contains("\"PLANNER_RESPONSE\"")
                    || eliv_providers::codex::is_usage_line(s) =>
            {
                s.trim_end().to_string()
            }
            Ok(_) => String::new(),
            Err(_) => {
                let s = String::from_utf8_lossy(&buf);
                if s.contains("\"usage\"")
                    || s.contains("\"PLANNER_RESPONSE\"")
                    || eliv_providers::codex::is_usage_line(&s)
                {
                    s.trim_end().to_string()
                } else {
                    String::new()
                }
            }
        };
        lines.push(line);
    }
    Ok((lines, consumed))
}

fn path_dedup_key(path: &FsPath) -> String {
    let norm = normalize_path(path);
    if cfg!(windows) {
        norm.to_ascii_lowercase()
    } else {
        norm
    }
}

// ---------------------------------------------------------------------------
// HTTP handlers
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub(crate) struct UsageSummaryParams {
    range: Option<String>,
    source: Option<String>,
    profile: Option<String>,
    tz_offset_mins: Option<i32>,
}

pub(crate) async fn get_usage_summary(
    State(state): State<Arc<AppState>>,
    Query(params): Query<UsageSummaryParams>,
) -> Result<Json<UsageSummaryResponse>, ApiError> {
    let range = match params.range.as_deref() {
        Some(raw) => UsageRange::parse(raw)
            .ok_or_else(|| ApiError::bad_request(format!("Invalid range: {raw}")))?,
        None => UsageRange::D30,
    };
    let source = match params.source.as_deref() {
        Some(raw) => UsageSourceFilter::parse(raw)
            .ok_or_else(|| ApiError::bad_request(format!("Invalid source: {raw}")))?,
        None => UsageSourceFilter::All,
    };
    let profile = params
        .profile
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let tz_offset_mins = params.tz_offset_mins.unwrap_or(0).clamp(-720, 840);

    let cache_key = SummaryCacheKey {
        range: range.as_str(),
        source: match source {
            UsageSourceFilter::All => "all",
            UsageSourceFilter::Eliv => "eliv",
            UsageSourceFilter::External => "external",
        },
        profile: profile.clone(),
        tz_offset_mins,
    };
    if let Some(cached) = state.usage.get_cached(&cache_key) {
        return Ok(Json(cached));
    }

    let query = UsageQuery {
        range,
        source,
        profile,
        tz_offset_mins,
    };
    let st = Arc::clone(&state);
    let summary = tokio::task::spawn_blocking(move || -> eliv_core::Result<UsageSummaryResponse> {
        let cache_epoch = st.usage.current_cache_epoch();
        let config = st.db.get_usage_config()?;
        let profiles: Vec<ProfileDisplayMeta> = st
            .db
            .list_profiles()?
            .into_iter()
            .map(|p| ProfileDisplayMeta {
                label: p
                    .config
                    .label
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| p.name.clone()),
                harness: p.config.harness,
                badge: eliv_core::profiles::clean_badge(p.config.badge.as_deref())
                    .ok()
                    .flatten(),
                name: p.name,
            })
            .collect();
        let session_titles: HashMap<String, String> = st
            .db
            .list_sessions(None)?
            .into_iter()
            .map(|s| (s.id, s.title))
            .collect();
        let indexer = st.usage.status();
        let resp = st.usage.with_reader(|store| {
            store.query_summary(&query, &config, &profiles, &session_titles, indexer, now_ms())
        })?;
        st.usage.put_cached(cache_key, cache_epoch, &resp);
        Ok(resp)
    })
    .await
    .map_err(|e| ApiError::internal(format!("Usage query task failed: {e}")))?
    .map_err(|e| ApiError::internal(e.to_string()))?;

    Ok(Json(summary))
}

pub(crate) async fn get_usage_config(
    State(state): State<Arc<AppState>>,
) -> Result<Json<UsageConfig>, ApiError> {
    let config = state
        .db
        .get_usage_config()
        .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(config))
}

pub(crate) async fn patch_usage_config(
    State(state): State<Arc<AppState>>,
    Json(patch): Json<UsageConfigPatch>,
) -> Result<Json<UsageConfig>, ApiError> {
    let prev = state
        .db
        .get_usage_config()
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let mut next = prev.clone();
    apply_usage_config_patch(&mut next, patch).map_err(|e| ApiError::bad_request(e.to_string()))?;
    state
        .db
        .save_usage_config(&next)
        .map_err(|e| ApiError::internal(e.to_string()))?;

    state.usage.invalidate_cache();
    if prev.external_log_access != next.external_log_access
        || prev.retention_days != next.retention_days
    {
        state.usage.request_sweep();
    }
    state.broadcast(ServerEvent::UsageUpdated);
    Ok(Json(next))
}

#[derive(Debug, Serialize)]
pub(crate) struct UsageRefreshResponse {
    queued: bool,
    indexer: UsageIndexerStatus,
}

pub(crate) async fn refresh_usage(
    State(state): State<Arc<AppState>>,
) -> Result<Json<UsageRefreshResponse>, ApiError> {
    state.usage.request_sweep();
    let st = Arc::clone(&state);
    let indexer = tokio::task::spawn_blocking(move || st.usage.status())
        .await
        .map_err(|e| ApiError::internal(format!("Usage status task failed: {e}")))?;
    Ok(Json(UsageRefreshResponse {
        queued: true,
        indexer,
    }))
}

pub(crate) async fn get_pricing_catalog() -> Json<Vec<PricingCatalogEntry>> {
    Json(bundled_pricing_catalog())
}

pub(crate) async fn get_session_usage(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<SessionUsageSummary>, ApiError> {
    let session = state
        .db
        .get_session(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Session {id} not found")))?;

    let st = Arc::clone(&state);
    let summary = tokio::task::spawn_blocking(move || -> eliv_core::Result<SessionUsageSummary> {
        let config = st.db.get_usage_config()?;
        st.usage.with_reader(|store| {
            store.query_session_usage(
                &session.id,
                session.native_session_id.as_deref(),
                session.harness,
                &config,
            )
        })
    })
    .await
    .map_err(|e| ApiError::internal(format!("Session usage task failed: {e}")))?
    .map_err(|e| ApiError::internal(e.to_string()))?;

    Ok(Json(summary))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eliv_core::config::ElivConfig;
    use eliv_core::db::{Db, NewSession};
    use eliv_core::git::GitSnapshot;
    use eliv_core::types::{SessionKind, SessionStatus, TitleSource};
    use eliv_pty::PtyManager;
    use serde_json::json;
    use std::collections::BTreeMap;

    #[test]
    fn sweep_indexes_eliv_and_opted_in_external_logs_with_subagents() {
        let dir = std::env::temp_dir().join(format!(
            "eliv-usage-srv-{}",
            ulid::Ulid::new().to_string().to_lowercase()
        ));
        let data_dir = dir.join("data");
        let claude_cfg = dir.join("claude-cfg");
        let proj_dir = claude_cfg.join("projects").join("repo");
        let sub_dir = proj_dir.join("nat-1").join("subagents");
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::create_dir_all(&sub_dir).unwrap();

        let main_log = proj_dir.join("nat-1.jsonl");
        let sub_log = sub_dir.join("agent-sub1.jsonl");
        let ext_log = proj_dir.join("nat-ext.jsonl");
        let ts = "2026-12-10T06:00:00Z";
        std::fs::write(
            &main_log,
            format!(
                "{}\n{}\n",
                json!({
                    "type": "assistant", "isSidechain": false, "timestamp": ts,
                    "message": { "id": "m1", "model": "claude-opus-5-5", "usage": {
                        "input_tokens": 100, "cache_read_input_tokens": 900,
                        "cache_creation_input_tokens": 200, "output_tokens": 50
                    }}
                }),
                json!({
                    "type": "assistant", "isSidechain": false, "timestamp": ts,
                    "message": { "id": "m1", "model": "claude-opus-5-5", "usage": {
                        "input_tokens": 100, "cache_read_input_tokens": 900,
                        "cache_creation_input_tokens": 200, "output_tokens": 50
                    }}
                })
            ),
        )
        .unwrap();
        std::fs::write(
            &sub_log,
            format!(
                "{}\n",
                json!({
                    "type": "assistant", "isSidechain": true, "timestamp": ts,
                    "message": { "id": "m_sub", "model": "claude-sonnet-5-5", "usage": {
                        "input_tokens": 50, "cache_read_input_tokens": 450, "output_tokens": 25
                    }}
                })
            ),
        )
        .unwrap();
        std::fs::write(
            &ext_log,
            format!(
                "{}\n",
                json!({
                    "type": "assistant", "isSidechain": false, "timestamp": ts,
                    "message": { "id": "m_ext", "model": "claude-opus-5-5", "usage": {
                        "input_tokens": 500, "cache_read_input_tokens": 1500, "output_tokens": 100
                    }}
                })
            ),
        )
        .unwrap();

        let db = Db::open(&data_dir.join("eliv.db")).unwrap();
        let mut env = BTreeMap::new();
        env.insert("CLAUDE_CONFIG_DIR".into(), normalize_path(&claude_cfg));
        let profile = ProfileConfig {
            env,
            ..ProfileConfig::starter_for(HarnessKind::Claude)
        };
        db.create_profile("claude", &profile).unwrap();
        let dir_str = normalize_path(&dir);
        let main_log_str = normalize_path(&main_log);
        let project = db.upsert_project("proj1", "Demo", &dir_str, None).unwrap();
        db.create_session(NewSession {
            id: "sess1",
            project_id: &project.id,
            profile_name: "claude",
            harness: HarnessKind::Claude,
            kind: SessionKind::Interactive,
            parent_session_id: None,
            title: "Demo session",
            title_source: TitleSource::Auto,
            status: SessionStatus::Idle,
            cwd: &dir_str,
            native_session_id: Some("nat-1"),
            transcript_path: Some(&main_log_str),
            git: GitSnapshot::default(),
            created_at: None,
            last_activity_at: None,
        })
        .unwrap();

        let state = Arc::new(AppState::new(
            ElivConfig::default(),
            dir.join("config.toml"),
            data_dir.clone(),
            None,
            db,
            PtyManager::new(16 * 1024),
            "http://127.0.0.1:7420".into(),
        ));

        let mut store = UsageStore::open(&data_dir.join("usage.db")).unwrap();
        assert!(sweep(&state, &mut store));

        let cfg = state.db.get_usage_config().unwrap();
        let sess = store
            .query_session_usage("sess1", Some("nat-1"), HarnessKind::Claude, &cfg)
            .unwrap();
        // Main (deduped) + subagent = 2 turns, 1350 cache read.
        assert_eq!(sess.totals.turns, 2);
        assert_eq!(sess.totals.cache_read_tokens, 1350);

        // Enable external access for `claude` and re-sweep -> external log is picked up.
        let mut next_cfg = cfg;
        next_cfg.external_log_access.insert("claude".into(), true);
        state.db.save_usage_config(&next_cfg).unwrap();
        assert!(sweep(&state, &mut store));

        let sum = store
            .query_summary(
                &UsageQuery {
                    range: UsageRange::All,
                    source: UsageSourceFilter::All,
                    profile: None,
                    tz_offset_mins: 0,
                },
                &next_cfg,
                &[],
                &HashMap::new(),
                UsageIndexerStatus::default(),
                now_ms(),
            )
            .unwrap();
        assert_eq!(sum.totals.turns, 3);
        assert_eq!(sum.totals.sessions, 2);

        // 1) After `/clear` changes the ELIV session's native_session_id, the earlier log must
        //    keep its ELIV ownership instead of being downgraded to External.
        let cleared_log = proj_dir.join("nat-2.jsonl");
        std::fs::write(
            &cleared_log,
            format!(
                "{}\n",
                json!({
                    "type": "assistant", "isSidechain": false, "timestamp": ts,
                    "message": { "id": "m_after_clear", "model": "claude-opus-5-5", "usage": {
                        "input_tokens": 100, "cache_read_input_tokens": 200, "output_tokens": 30
                    }}
                })
            ),
        )
        .unwrap();
        let cleared_str = normalize_path(&cleared_log);
        state
            .db
            .update_session_native("sess1", Some("nat-2"), Some(&cleared_str))
            .unwrap();
        assert!(sweep(&state, &mut store));
        let main_cursor = store.file_cursor(&main_log_str).unwrap().unwrap();
        assert_eq!(main_cursor.eliv_session_id.as_deref(), Some("sess1"));
        assert_eq!(main_cursor.source, UsageSource::Eliv);

        // 2) If an external log grew BEFORE being imported into ELIV, BOTH earlier and new turns
        //    must attribute to the new ELIV session.
        let mut ext_content = std::fs::read_to_string(&ext_log).unwrap();
        ext_content.push_str(&format!(
            "{}\n",
            json!({
                "type": "assistant", "isSidechain": false, "timestamp": ts,
                "message": { "id": "m_ext_2", "model": "claude-opus-5-5", "usage": {
                    "input_tokens": 300, "cache_read_input_tokens": 400, "output_tokens": 50
                }}
            })
        ));
        std::fs::write(&ext_log, ext_content).unwrap();
        let ext_log_str = normalize_path(&ext_log);
        state
            .db
            .create_session(NewSession {
                id: "sess_imported",
                project_id: &project.id,
                profile_name: "claude",
                harness: HarnessKind::Claude,
                kind: SessionKind::Interactive,
                parent_session_id: None,
                title: "Imported session",
                title_source: TitleSource::Auto,
                status: SessionStatus::Settled,
                cwd: &dir_str,
                native_session_id: Some("nat-ext"),
                transcript_path: Some(&ext_log_str),
                git: GitSnapshot::default(),
                created_at: None,
                last_activity_at: None,
            })
            .unwrap();
        assert!(sweep(&state, &mut store));
        let imported_usage = store
            .query_session_usage("sess_imported", Some("nat-ext"), HarnessKind::Claude, &next_cfg)
            .unwrap();
        assert_eq!(imported_usage.totals.turns, 2);
        let eliv_only = store
            .query_summary(
                &UsageQuery {
                    range: UsageRange::All,
                    source: UsageSourceFilter::Eliv,
                    profile: None,
                    tz_offset_mins: 0,
                },
                &next_cfg,
                &[],
                &HashMap::new(),
                UsageIndexerStatus::default(),
                now_ms(),
            )
            .unwrap();
        // sess1 (m1 + m_sub + m_after_clear = 3) + sess_imported (m_ext + m_ext_2 = 2) = 5 ELIV turns.
        assert_eq!(eliv_only.totals.turns, 5);

        // No-op sweep still advances `last_scanned_at` (actual sweep completion timestamp).
        let before_noop = state.usage.status().last_scanned_at.unwrap();
        std::thread::sleep(Duration::from_millis(5));
        assert!(!sweep(&state, &mut store));
        let after_noop = state.usage.status().last_scanned_at.unwrap();
        assert!(after_noop >= before_noop);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn coalesce_sweep_inbox_terminates_and_deduplicates_interleaved_sessions() {
        let (tx, rx) = channel();
        let t_early = Instant::now();
        let t_late = t_early + Duration::from_secs(5);
        tx.send(Job::Sweep).unwrap();
        tx.send(Job::Session {
            id: "s1".into(),
            not_before: t_late,
        })
        .unwrap();
        tx.send(Job::Sweep).unwrap();
        tx.send(Job::Session {
            id: "s1".into(),
            not_before: t_early,
        })
        .unwrap();
        tx.send(Job::Session {
            id: "s2".into(),
            not_before: t_late,
        })
        .unwrap();

        let deferred = coalesce_sweep_inbox(&rx);
        assert_eq!(deferred.len(), 2);
        assert_eq!(deferred[0], ("s1".into(), t_early));
        assert_eq!(deferred[1], ("s2".into(), t_late));
        assert!(rx.try_recv().is_err(), "inbox must be completely drained");
    }

    #[test]
    fn response_cache_skips_insert_when_epoch_changes_mid_query() {
        let svc = UsageService::new(FsPath::new("."));
        let key = SummaryCacheKey {
            range: "30d",
            source: "all",
            profile: None,
            tz_offset_mins: 0,
        };
        let dummy = UsageSummaryResponse {
            range: UsageRange::D30,
            source: UsageSourceFilter::All,
            profile: None,
            granularity: "day".into(),
            totals: Default::default(),
            series: Vec::new(),
            profiles: Vec::new(),
            models: Vec::new(),
            top_sessions: Vec::new(),
            unpriced_models: Vec::new(),
            indexer: UsageIndexerStatus::default(),
        };

        let start_epoch = svc.current_cache_epoch();
        // Simulate a pricing/config update invalidating the cache while the query was running.
        svc.invalidate_cache();
        svc.put_cached(key.clone(), start_epoch, &dummy);
        assert!(
            svc.get_cached(&key).is_none(),
            "stale response from an older epoch must not populate the cache"
        );

        let fresh_epoch = svc.current_cache_epoch();
        svc.put_cached(key.clone(), fresh_epoch, &dummy);
        assert!(svc.get_cached(&key).is_some());
    }
}
