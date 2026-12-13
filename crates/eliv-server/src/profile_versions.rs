//! Non-blocking, stat-cached CLI version probing and ephemeral PTY harness updates.
//!
//! Version checks deduplicate by canonical binary path (`claude` and `claude-api` trigger one
//! probe) and cache by `(file_len, modified_ms)` so unchanged binaries never re-exec `--version`.
//! Updates spawn each harness's official update command inside a non-persisted PTY (never stored
//! in SQLite or shown in the session rail) with at most one concurrent update per binary.

use crate::routes::ApiError;
use crate::state::AppState;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use eliv_core::config::ProfileConfig;
use eliv_core::profiles::{canonical_binary_key, resolve_binary_availability};
use eliv_core::types::{
    HarnessKind, ProfileUpdateState, ProfileUpdateView, ProfileVersionUpdate, ServerEvent, now_ms,
};
use eliv_providers::{is_batch_shim, probe_binary_version, provider_for};
use eliv_pty::PtyOutputSnapshot;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};
use tokio::sync::{Notify, Semaphore};

const VERSION_PROBE_TIMEOUT: Duration = Duration::from_secs(4);
/// Batch shims (like `pi.cmd`) rarely change mtime when their underlying package updates, so
/// their cached version expires after a short soft TTL (explicit Refresh/Update always bypasses).
const SHIM_CACHE_TTL: Duration = Duration::from_secs(300);
/// Failed/timed-out `--version` probes (`None`) expire quickly so transient cold-start scans or
/// fixed environments recover without requiring a forced refresh.
const NEGATIVE_CACHE_TTL: Duration = Duration::from_secs(20);
const REPLAY_SNAPSHOT_TIMEOUT: Duration = Duration::from_millis(1500);
const MAX_CONCURRENT_PROBES: usize = 4;
const MAX_RETAINED_RUNS: usize = 16;
const FINISHED_RUN_TTL_MS: i64 = 10 * 60 * 1000;

#[derive(Debug, Clone)]
struct CachedBinaryVersion {
    version: Option<String>,
    file_len: u64,
    modified_ms: u128,
    probed_at: Instant,
    is_shim: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    file_len: u64,
    modified_ms: u128,
}

fn read_file_stamp(path: &FsPath) -> Option<FileStamp> {
    let meta = std::fs::metadata(path).ok()?;
    let modified_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis());
    Some(FileStamp {
        file_len: meta.len(),
        modified_ms,
    })
}

/// Stat-cached, canonical-path-deduplicated store for installed CLI versions.
pub struct BinaryVersionCache {
    entries: Mutex<HashMap<String, CachedBinaryVersion>>,
    /// Maps each in-flight canonical binary key to cold-start sessions waiting for `spawned_version`.
    in_flight: Mutex<HashMap<String, Vec<(String, u64)>>>,
    epochs: Mutex<HashMap<String, u64>>,
    permits: Arc<Semaphore>,
}

impl Default for BinaryVersionCache {
    fn default() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            in_flight: Mutex::new(HashMap::new()),
            epochs: Mutex::new(HashMap::new()),
            permits: Arc::new(Semaphore::new(MAX_CONCURRENT_PROBES)),
        }
    }
}

impl BinaryVersionCache {
    /// Cached version lookup for hot paths like `/api/bootstrap` and `/api/profiles`.
    pub fn peek_cached(&self, path: &FsPath) -> Option<String> {
        let key = canonical_binary_key(path);
        self.peek_by_key(&key)
    }

    pub fn peek_by_key(&self, key: &str) -> Option<String> {
        self.entries
            .lock()
            .expect("binary versions mutex poisoned")
            .get(key)
            .and_then(|e| e.version.clone())
    }

    /// Returns `Some(version)` when the cached entry still matches the file's `(size, mtime)`
    /// (and soft TTL for batch shims / negative entries), or `None` when a fresh `--version` probe is needed.
    pub fn lookup_fresh(&self, path: &FsPath) -> Option<Option<String>> {
        let key = canonical_binary_key(path);
        let stamp = read_file_stamp(path)?;
        let entries = self.entries.lock().expect("binary versions mutex poisoned");
        let entry = entries.get(&key)?;
        if entry.file_len != stamp.file_len || entry.modified_ms != stamp.modified_ms {
            return None;
        }
        if entry.version.is_none() && entry.probed_at.elapsed() >= NEGATIVE_CACHE_TTL {
            return None;
        }
        if entry.is_shim && entry.probed_at.elapsed() >= SHIM_CACHE_TTL {
            return None;
        }
        Some(entry.version.clone())
    }

    pub fn store(&self, key: String, path: &FsPath, version: Option<String>) {
        let stamp = read_file_stamp(path).unwrap_or(FileStamp {
            file_len: 0,
            modified_ms: 0,
        });
        self.store_with_stamp(key, path, stamp, version);
    }

    fn store_with_stamp(&self, key: String, path: &FsPath, stamp: FileStamp, version: Option<String>) {
        let entry = CachedBinaryVersion {
            version,
            file_len: stamp.file_len,
            modified_ms: stamp.modified_ms,
            probed_at: Instant::now(),
            is_shim: is_batch_shim(path),
        };
        self.entries
            .lock()
            .expect("binary versions mutex poisoned")
            .insert(key, entry);
    }

    pub fn invalidate(&self, path: &FsPath) {
        let key = canonical_binary_key(path);
        self.invalidate_by_key(&key);
    }

    pub fn invalidate_by_key(&self, key: &str) {
        self.entries
            .lock()
            .expect("binary versions mutex poisoned")
            .remove(key);
    }

    /// Claims an in-flight probe slot for `key`. Returns `true` when the caller should spawn the
    /// probe; returns `false` when a probe is already running (enqueuing `waiter` so it still
    /// receives `spawned_version` when the active probe finishes).
    fn claim_probe(&self, key: &str, waiter: Option<(String, u64)>) -> bool {
        let mut guard = self
            .in_flight
            .lock()
            .expect("binary probe in-flight mutex poisoned");
        if let Some(waiters) = guard.get_mut(key) {
            if let Some(w) = waiter {
                waiters.push(w);
            }
            return false;
        }
        guard.insert(key.to_string(), waiter.into_iter().collect());
        true
    }

    fn finish_probe(&self, key: &str) -> Vec<(String, u64)> {
        self.in_flight
            .lock()
            .expect("binary probe in-flight mutex poisoned")
            .remove(key)
            .unwrap_or_default()
    }

    pub fn binary_epoch(&self, key: &str) -> u64 {
        self.epochs
            .lock()
            .expect("binary epochs mutex poisoned")
            .get(key)
            .copied()
            .unwrap_or(0)
    }

    pub fn bump_binary_epoch(&self, key: &str) -> u64 {
        let mut guard = self.epochs.lock().expect("binary epochs mutex poisoned");
        let next = guard.get(key).copied().unwrap_or(0).saturating_add(1);
        guard.insert(key.to_string(), next);
        next
    }
}

struct ProfileUpdateRecord {
    view: ProfileUpdateView,
    canonical_key: String,
    final_output: Option<PtyOutputSnapshot>,
    output_ready: Arc<Notify>,
}

#[derive(Default)]
struct ProfileUpdateStore {
    runs: HashMap<String, ProfileUpdateRecord>,
    by_pty: HashMap<String, String>,
    active_by_binary: HashMap<String, String>,
}

impl ProfileUpdateStore {
    fn prune_stale(&mut self) {
        let cutoff = now_ms() - FINISHED_RUN_TTL_MS;
        let mut finished: Vec<(String, i64, String)> = self
            .runs
            .iter()
            .filter(|(_, r)| r.view.state != ProfileUpdateState::Running)
            .map(|(id, r)| {
                (
                    id.clone(),
                    r.view.finished_at.unwrap_or(r.view.started_at),
                    r.view.pty_id.clone(),
                )
            })
            .collect();
        finished.sort_by_key(|(_, ts, _)| *ts);
        let excess = finished.len().saturating_sub(MAX_RETAINED_RUNS);
        for (idx, (id, ts, pty_id)) in finished.into_iter().enumerate() {
            if idx < excess || ts < cutoff {
                self.runs.remove(&id);
                self.by_pty.remove(&pty_id);
            }
        }
    }
}

enum ClaimRunResult {
    Claimed(ProfileUpdateView),
    Existing(ProfileUpdateView),
}

/// Manages ephemeral, non-persisted PTY runs for updating harness CLIs.
#[derive(Default)]
pub struct ProfileUpdateManager {
    inner: Mutex<ProfileUpdateStore>,
}

impl ProfileUpdateManager {
    pub fn list_views(&self) -> Vec<ProfileUpdateView> {
        let mut store = self.inner.lock().expect("profile updates mutex poisoned");
        store.prune_stale();
        let mut list: Vec<ProfileUpdateView> = store.runs.values().map(|r| r.view.clone()).collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.started_at));
        list
    }

    /// Returns the captured final PTY scrollback for a finished update run so WebSockets connecting
    /// right after a fast exit still receive the full replay before closing.
    pub async fn replay_snapshot(&self, pty_id: &str) -> Option<PtyOutputSnapshot> {
        let (run_id, notify) = {
            let store = self.inner.lock().expect("profile updates mutex poisoned");
            let run_id = store.by_pty.get(pty_id)?.clone();
            let rec = store.runs.get(&run_id)?;
            if let Some(snap) = &rec.final_output {
                return Some(snap.clone());
            }
            (run_id, Arc::clone(&rec.output_ready))
        };

        // Arm the waiter before re-checking under lock so an EOF arriving in between cannot be lost.
        let notified = notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        {
            let store = self.inner.lock().expect("profile updates mutex poisoned");
            if let Some(snap) = store.runs.get(&run_id).and_then(|r| r.final_output.as_ref()) {
                return Some(snap.clone());
            }
        }

        let _ = tokio::time::timeout(REPLAY_SNAPSHOT_TIMEOUT, notified).await;
        self.inner
            .lock()
            .expect("profile updates mutex poisoned")
            .runs
            .get(&run_id)
            .and_then(|r| r.final_output.clone())
    }

    /// Atomically claims the 1-per-binary lock for `canonical_key`. Returns `Claimed` when
    /// claimed or `Existing` if another update is already running for that binary.
    fn try_claim_run(
        &self,
        canonical_key: &str,
        build: impl FnOnce() -> ProfileUpdateRecord,
    ) -> ClaimRunResult {
        let mut store = self.inner.lock().expect("profile updates mutex poisoned");
        store.prune_stale();
        if let Some(existing_id) = store.active_by_binary.get(canonical_key).cloned()
            && let Some(rec) = store.runs.get(&existing_id)
        {
            return ClaimRunResult::Existing(rec.view.clone());
        }
        let rec = build();
        let run_id = rec.view.run_id.clone();
        let pty_id = rec.view.pty_id.clone();
        let key = rec.canonical_key.clone();
        let view = rec.view.clone();
        store.runs.insert(run_id.clone(), rec);
        store.by_pty.insert(pty_id, run_id.clone());
        store.active_by_binary.insert(key, run_id);
        ClaimRunResult::Claimed(view)
    }

    fn mark_exited(&self, run_id: &str, exit_code: i32, killed: bool) -> Option<ProfileUpdateView> {
        let mut store = self.inner.lock().expect("profile updates mutex poisoned");
        let (key, view) = {
            let rec = store.runs.get_mut(run_id)?;
            rec.view.state = if killed {
                ProfileUpdateState::Cancelled
            } else if exit_code == 0 {
                ProfileUpdateState::Succeeded
            } else {
                ProfileUpdateState::Failed
            };
            rec.view.exit_code = Some(exit_code);
            rec.view.finished_at = Some(now_ms());
            (rec.canonical_key.clone(), rec.view.clone())
        };
        if store
            .active_by_binary
            .get(&key)
            .is_some_and(|id| id == run_id)
        {
            store.active_by_binary.remove(&key);
        }
        Some(view)
    }

    fn set_version_after(&self, run_id: &str, version: Option<String>) -> Option<ProfileUpdateView> {
        let mut store = self.inner.lock().expect("profile updates mutex poisoned");
        let rec = store.runs.get_mut(run_id)?;
        rec.view.version_after = version;
        Some(rec.view.clone())
    }

    fn set_final_output(
        &self,
        run_id: &str,
        snapshot: PtyOutputSnapshot,
        warning: Option<String>,
    ) -> Option<ProfileUpdateView> {
        let (notify, changed) = {
            let mut store = self.inner.lock().expect("profile updates mutex poisoned");
            let rec = store.runs.get_mut(run_id)?;
            rec.final_output = Some(snapshot);
            rec.view.warning = warning;
            // EOF and process exit arrive on independent threads. If EOF won,
            // mark_exited will publish the diagnostic along with the exit status.
            let late = rec.view.warning.is_some() && rec.view.state == ProfileUpdateState::Succeeded;
            (Arc::clone(&rec.output_ready), late.then(|| rec.view.clone()))
        };
        notify.notify_waiters();
        changed
    }

    fn remove_run(&self, run_id: &str) -> Option<(String, String, bool)> {
        let mut store = self.inner.lock().expect("profile updates mutex poisoned");
        let rec = store.runs.remove(run_id)?;
        store.by_pty.remove(&rec.view.pty_id);
        if store
            .active_by_binary
            .get(&rec.canonical_key)
            .is_some_and(|id| id == run_id)
        {
            store.active_by_binary.remove(&rec.canonical_key);
        }
        Some((
            rec.view.pty_id,
            rec.canonical_key,
            rec.view.state == ProfileUpdateState::Running,
        ))
    }

    fn active_run(&self, key: &str) -> Option<ProfileUpdateView> {
        let store = self.inner.lock().expect("profile updates mutex poisoned");
        let id = store.active_by_binary.get(key)?;
        Some(store.runs.get(id)?.view.clone())
    }

    fn get_view(&self, run_id: &str) -> Option<ProfileUpdateView> {
        self.inner
            .lock()
            .expect("profile updates mutex poisoned")
            .runs
            .get(run_id)
            .map(|r| r.view.clone())
    }
}

struct BinaryProbeGroup {
    harness: HarnessKind,
    path: PathBuf,
    env: BTreeMap<String, String>,
    names: Vec<String>,
}

/// Schedules non-blocking version probes for all configured updatable profiles whose binary cache
/// entry is missing or stale (or all of them when `force` is true). Returns the profile names
/// currently being probed (already in-flight or newly scheduled).
pub fn schedule_profile_version_probes(state: &Arc<AppState>, force: bool) -> Vec<String> {
    let profiles = state.profiles_map();
    let mut by_key: BTreeMap<String, BinaryProbeGroup> = BTreeMap::new();
    for (name, cfg) in &profiles {
        if provider_for(cfg.harness).version_args().is_none() {
            continue;
        }
        let (available, Some(resolved)) = resolve_binary_availability(&cfg.binary) else {
            continue;
        };
        if !available {
            continue;
        }
        let path = PathBuf::from(&resolved);
        let key = canonical_binary_key(&path);
        by_key
            .entry(key)
            .and_modify(|entry| entry.names.push(name.clone()))
            .or_insert_with(|| BinaryProbeGroup {
                harness: cfg.harness,
                path,
                env: cfg.env.clone(),
                names: vec![name.clone()],
            });
    }

    let mut probing_profiles = Vec::new();
    for (key, group) in by_key {
        let BinaryProbeGroup {
            harness,
            path,
            env,
            names,
        } = group;
        if !force && state.binary_versions.lookup_fresh(&path).is_some() {
            continue;
        }
        probing_profiles.extend(names);
        if !state.binary_versions.claim_probe(&key, None) {
            continue;
        }
        spawn_binary_probe(Arc::clone(state), key, harness, path, env);
    }
    probing_profiles.sort();
    probing_profiles.dedup();
    probing_profiles
}

/// Schedules a single binary probe (used on cold session spawn to backfill `spawned_version` with
/// zero spawn latency). Guards against racing with an update via `binary_epoch`, and attaches to
/// an already-in-flight probe when one is running for the same binary.
pub fn schedule_session_version_backfill(
    state: &Arc<AppState>,
    session_id: String,
    harness: HarnessKind,
    program: PathBuf,
    env: BTreeMap<String, String>,
) {
    if provider_for(harness).version_args().is_none() || !program.is_file() {
        return;
    }
    let key = canonical_binary_key(&program);
    let epoch = state.binary_versions.binary_epoch(&key);
    if !state.binary_versions.claim_probe(&key, Some((session_id, epoch))) {
        return;
    }
    spawn_binary_probe(Arc::clone(state), key, harness, program, env);
}

fn spawn_binary_probe(
    state: Arc<AppState>,
    key: String,
    harness: HarnessKind,
    path: PathBuf,
    env: BTreeMap<String, String>,
) {
    tokio::spawn(async move {
        let permit = state.binary_versions.permits.clone().acquire_owned().await;
        let expected_epoch = state.binary_versions.binary_epoch(&key);
        let pre_stamp = read_file_stamp(&path);
        let probe_path = path.clone();
        let version = tokio::task::spawn_blocking(move || {
            probe_binary_version(harness, &probe_path, &env, VERSION_PROBE_TIMEOUT)
        })
        .await
        .ok()
        .flatten();
        drop(permit);

        let waiters = state.binary_versions.finish_probe(&key);
        let current_epoch = state.binary_versions.binary_epoch(&key);
        let post_stamp = read_file_stamp(&path);
        let still_current = current_epoch == expected_epoch && post_stamp == pre_stamp;

        if still_current {
            if let Some(stamp) = pre_stamp {
                state
                    .binary_versions
                    .store_with_stamp(key.clone(), &path, stamp, version.clone());
            } else {
                state.binary_versions.store(key.clone(), &path, version.clone());
            }
            broadcast_versions_for_binary(&state, &key, version.clone());
        }

        if let Some(ver) = version {
            for (session_id, waiter_epoch) in waiters {
                if current_epoch == waiter_epoch
                    && post_stamp == pre_stamp
                    && state.pty.is_alive(&session_id)
                {
                    state.set_session_spawned_version_if_unset(&session_id, ver.clone());
                    if let Ok(Some(record)) = state.db.get_session(&session_id) {
                        state.broadcast(ServerEvent::SessionUpsert {
                            session: state.session_view(record),
                        });
                    }
                }
            }
        }
    });
}

fn broadcast_versions_for_binary(state: &AppState, canonical_key: &str, version: Option<String>) {
    let profiles = state.profiles_map();
    let mut updates = Vec::new();
    for (name, cfg) in &profiles {
        let (available, Some(resolved)) = resolve_binary_availability(&cfg.binary) else {
            continue;
        };
        if !available {
            continue;
        }
        if canonical_binary_key(FsPath::new(&resolved)) == canonical_key {
            updates.push(ProfileVersionUpdate {
                name: name.clone(),
                resolved_path: Some(resolved),
                version: version.clone(),
            });
        }
    }
    if !updates.is_empty() {
        state.broadcast(ServerEvent::ProfileVersionsUpdated { updates });
    }
}

/// Returns every configured profile name whose resolved binary matches `canonical_key`.
pub fn profiles_sharing_binary(
    profiles: &BTreeMap<String, ProfileConfig>,
    canonical_key: &str,
) -> Vec<String> {
    profiles
        .iter()
        .filter_map(|(name, cfg)| {
            let (available, Some(resolved)) = resolve_binary_availability(&cfg.binary) else {
                return None;
            };
            if available && canonical_binary_key(FsPath::new(&resolved)) == canonical_key {
                Some(name.clone())
            } else {
                None
            }
        })
        .collect()
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct RefreshVersionsQuery {
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct RefreshVersionsResp {
    pub versions: BTreeMap<String, Option<String>>,
    pub probing: Vec<String>,
}

pub(crate) async fn refresh_profile_versions(
    State(state): State<Arc<AppState>>,
    Query(query): Query<RefreshVersionsQuery>,
) -> Json<RefreshVersionsResp> {
    let probing = schedule_profile_version_probes(&state, query.force);
    let versions = state
        .public_profiles()
        .into_iter()
        .map(|p| (p.name, p.version))
        .collect();
    Json(RefreshVersionsResp { versions, probing })
}

pub(crate) async fn list_profile_updates(
    State(state): State<Arc<AppState>>,
) -> Json<Vec<ProfileUpdateView>> {
    Json(state.profile_updates.list_views())
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct StartProfileUpdateReq {
    pub cols: Option<u16>,
    pub rows: Option<u16>,
}

/// Keep the installation path for locking and version probes. Only the updater process
/// runs from the temporary directory, which is dropped on spawn failure or process exit.
fn stage_updater(source: &FsPath, data_dir: &FsPath) -> std::io::Result<(PathBuf, tempfile::TempDir)> {
    let name = source.file_name().ok_or(std::io::ErrorKind::InvalidInput)?;
    let dir = tempfile::Builder::new().prefix("updater-").tempdir_in(data_dir)?;
    let target = dir.path().join(name);
    std::fs::copy(source, &target)?;
    Ok((target, dir))
}

pub(crate) async fn start_profile_update(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    body: Option<Json<StartProfileUpdateReq>>,
) -> Result<(StatusCode, Json<ProfileUpdateView>), ApiError> {
    let req = body.map(|Json(v)| v).unwrap_or_default();
    let Some(profile) = state.profile_config(&name) else {
        return Err(ApiError::not_found(format!("Profile '{name}' not found")));
    };
    let (available, Some(resolved_path)) = resolve_binary_availability(&profile.binary) else {
        return Err(ApiError::bad_request(format!(
            "Binary '{}' for profile '{name}' was not found on PATH",
            profile.binary
        )));
    };
    if !available {
        return Err(ApiError::bad_request(format!(
            "Binary '{}' for profile '{name}' is not available",
            profile.binary
        )));
    }
    let cwd = dirs::home_dir()
        .filter(|d| d.is_dir())
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(std::env::temp_dir);
    let provider = provider_for(profile.harness);
    let Some((mut spec, command_display)) = provider.build_update_spec(&profile, &cwd) else {
        return Err(ApiError::bad_request(format!(
            "Harness '{}' does not support in-app updates",
            profile.harness.as_str()
        )));
    };

    let program_path = PathBuf::from(&resolved_path);
    let canonical_key = canonical_binary_key(&program_path);

    let staging = if provider.stage_update_binary(&spec) {
        if let Some(active) = state.profile_updates.active_run(&canonical_key) {
            return Ok((StatusCode::OK, Json(active)));
        }
        let program = spec.program.clone();
        let dir = state.data_dir.clone();
        let (path, guard) = tokio::task::spawn_blocking(move || stage_updater(&program, &dir))
            .await
            .map_err(|err| ApiError::internal(err.to_string()))?
            .map_err(|err| ApiError::internal(format!("Could not prepare updater copy: {err}")))?;
        spec.program = path;
        Some(guard)
    } else {
        None
    };

    let all_profiles = state.profiles_map();
    let shared_profiles = profiles_sharing_binary(&all_profiles, &canonical_key);
    let version_before = state.binary_versions.peek_by_key(&canonical_key);

    let run_id = format!("upd-{}", ulid::Ulid::new());
    let pty_id = format!("upd-pty-{}", ulid::Ulid::new());
    let profile_label = profile
        .label
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| name.clone());

    // Atomically claim the 1-per-binary lock so concurrent clicks on profiles sharing an executable
    // (e.g. `claude` and `claude-api`) never race two updaters on disk.
    let view = match state.profile_updates.try_claim_run(&canonical_key, || {
        let view = ProfileUpdateView {
            run_id: run_id.clone(),
            pty_id: pty_id.clone(),
            profile_name: name.clone(),
            profile_label,
            harness: profile.harness,
            binary_path: resolved_path.clone(),
            shared_profiles,
            command_display,
            state: ProfileUpdateState::Running,
            version_before,
            version_after: None,
            warning: None,
            exit_code: None,
            started_at: now_ms(),
            finished_at: None,
        };
        ProfileUpdateRecord {
            view,
            canonical_key: canonical_key.clone(),
            final_output: None,
            output_ready: Arc::new(Notify::new()),
        }
    }) {
        ClaimRunResult::Claimed(claimed) => claimed,
        ClaimRunResult::Existing(existing) => return Ok((StatusCode::OK, Json(existing))),
    };
    state.binary_versions.bump_binary_epoch(&canonical_key);

    let rt_handle = tokio::runtime::Handle::current();
    let exit_state = Arc::clone(&state);
    let exit_run_id = run_id.clone();
    let exit_key = canonical_key.clone();
    let exit_program = program_path.clone();
    let exit_harness = profile.harness;
    let exit_env = profile.env.clone();

    let eof_state = Arc::clone(&state);
    let eof_run_id = run_id.clone();

    let cols = req.cols.unwrap_or(92);
    let rows = req.rows.unwrap_or(18);
    if let Err(err) = state.pty.spawn_with_eof(
        pty_id.clone(),
        &spec,
        cols,
        rows,
        move |info| {
            drop(staging);
            if let Some(updated) =
                exit_state
                    .profile_updates
                    .mark_exited(&exit_run_id, info.exit_code, info.killed)
            {
                exit_state.broadcast(ServerEvent::ProfileUpdateChanged { update: updated });
            }
            // Invalidate both the pre-update canonical key and the post-update canonical target
            // (handling symlink-managed CLIs like native Claude / Homebrew / Scoop) and bump epochs
            // so any older in-flight probe cannot overwrite the refreshed version.
            exit_state.binary_versions.invalidate_by_key(&exit_key);
            exit_state.binary_versions.bump_binary_epoch(&exit_key);
            let post_key = canonical_binary_key(&exit_program);
            if post_key != exit_key {
                exit_state.binary_versions.invalidate_by_key(&post_key);
                exit_state.binary_versions.bump_binary_epoch(&post_key);
            }
            let probe_state = Arc::clone(&exit_state);
            rt_handle.spawn(async move {
                let permit = probe_state.binary_versions.permits.clone().acquire_owned().await;
                let expected_epoch = probe_state.binary_versions.binary_epoch(&post_key);
                let pre_stamp = read_file_stamp(&exit_program);
                let probe_path = exit_program.clone();
                let new_ver = tokio::task::spawn_blocking(move || {
                    probe_binary_version(
                        exit_harness,
                        &probe_path,
                        &exit_env,
                        VERSION_PROBE_TIMEOUT,
                    )
                })
                .await
                .ok()
                .flatten();
                drop(permit);

                let post_stamp = read_file_stamp(&exit_program);
                if probe_state.binary_versions.binary_epoch(&post_key) == expected_epoch
                    && post_stamp == pre_stamp
                {
                    if let Some(stamp) = pre_stamp {
                        probe_state.binary_versions.store_with_stamp(
                            post_key.clone(),
                            &exit_program,
                            stamp,
                            new_ver.clone(),
                        );
                    } else {
                        probe_state.binary_versions.store(
                            post_key.clone(),
                            &exit_program,
                            new_ver.clone(),
                        );
                    }
                    broadcast_versions_for_binary(&probe_state, &post_key, new_ver.clone());
                }
                if let Some(final_view) = probe_state
                    .profile_updates
                    .set_version_after(&exit_run_id, new_ver)
                {
                    probe_state.broadcast(ServerEvent::ProfileUpdateChanged {
                        update: final_view,
                    });
                }
            });
        },
        move |snapshot| {
            let warning = provider.update_warning(&snapshot.snapshot);
            if let Some(update) = eof_state
                .profile_updates
                .set_final_output(&eof_run_id, snapshot, warning)
            {
                eof_state.broadcast(ServerEvent::ProfileUpdateChanged { update });
            }
        },
    ) {
        let _ = state.profile_updates.remove_run(&run_id);
        return Err(ApiError::internal(format!(
            "Failed to launch updater PTY: {err}"
        )));
    }

    // Re-read the live record so a sub-millisecond exit cannot be overwritten by a stale Running broadcast.
    let current = state.profile_updates.get_view(&run_id).unwrap_or(view);
    if current.state == ProfileUpdateState::Running {
        state.broadcast(ServerEvent::ProfileUpdateChanged {
            update: current.clone(),
        });
    }
    Ok((StatusCode::CREATED, Json(current)))
}

pub(crate) async fn cancel_profile_update(
    State(state): State<Arc<AppState>>,
    Path(run_id): Path<String>,
) -> Result<Json<ProfileUpdateView>, ApiError> {
    let Some(view) = state.profile_updates.get_view(&run_id) else {
        return Err(ApiError::not_found(format!(
            "Profile update run '{run_id}' not found"
        )));
    };
    if view.state == ProfileUpdateState::Running {
        state.pty.kill(&view.pty_id);
    }
    let latest = state
        .profile_updates
        .get_view(&run_id)
        .unwrap_or(view);
    Ok(Json(latest))
}

pub(crate) async fn dismiss_profile_update(
    State(state): State<Arc<AppState>>,
    Path(run_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let Some((pty_id, _, running)) = state.profile_updates.remove_run(&run_id) else {
        return Err(ApiError::not_found(format!(
            "Profile update run '{run_id}' not found"
        )));
    };
    if running {
        state.pty.kill(&pty_id);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_version_cache_hits_on_matching_stamp_and_misses_after_invalidate() {
        let dir = std::env::temp_dir().join(format!("eliv-ver-cache-{}", ulid::Ulid::new()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("fake-claude.exe");
        std::fs::write(&bin, b"v1").unwrap();

        let cache = BinaryVersionCache::default();
        let key = canonical_binary_key(&bin);
        assert!(cache.lookup_fresh(&bin).is_none());

        cache.store(key.clone(), &bin, Some("2.1.334".to_string()));
        assert_eq!(cache.peek_cached(&bin), Some("2.1.334".to_string()));
        assert_eq!(cache.lookup_fresh(&bin), Some(Some("2.1.334".to_string())));

        // Modifying file length invalidates the stat check automatically.
        std::fs::write(&bin, b"v2-longer").unwrap();
        assert!(cache.lookup_fresh(&bin).is_none());

        cache.store(key, &bin, Some("2.1.340".to_string()));
        assert_eq!(cache.lookup_fresh(&bin), Some(Some("2.1.340".to_string())));

        cache.invalidate(&bin);
        assert!(cache.peek_cached(&bin).is_none());
        assert!(cache.lookup_fresh(&bin).is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn binary_epoch_guards_against_stale_session_backfill() {
        let cache = BinaryVersionCache::default();
        assert_eq!(cache.binary_epoch("claude"), 0);
        assert_eq!(cache.bump_binary_epoch("claude"), 1);
        assert_eq!(cache.binary_epoch("claude"), 1);
    }

    #[test]
    fn claim_probe_queues_backfill_waiters_when_probe_already_in_flight() {
        let cache = BinaryVersionCache::default();
        assert!(cache.claim_probe("claude", None));
        assert!(!cache.claim_probe("claude", Some(("sess-1".to_string(), 0))));
        assert!(!cache.claim_probe("claude", Some(("sess-2".to_string(), 0))));
        let waiters = cache.finish_probe("claude");
        assert_eq!(
            waiters,
            vec![("sess-1".to_string(), 0), ("sess-2".to_string(), 0)]
        );
        assert!(cache.finish_probe("claude").is_empty());
    }

    #[test]
    fn negative_cache_entry_expires_after_ttl() {
        let dir = std::env::temp_dir().join(format!("eliv-neg-cache-{}", ulid::Ulid::new()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("fake-claude.exe");
        std::fs::write(&bin, b"v1").unwrap();

        let cache = BinaryVersionCache::default();
        let key = canonical_binary_key(&bin);
        cache.store(key.clone(), &bin, None);
        assert_eq!(cache.lookup_fresh(&bin), Some(None));

        // Backdate probed_at past NEGATIVE_CACHE_TTL and verify lookup_fresh requests a re-probe.
        {
            let mut entries = cache.entries.lock().unwrap();
            entries.get_mut(&key).unwrap().probed_at =
                Instant::now() - NEGATIVE_CACHE_TTL - Duration::from_secs(1);
        }
        assert_eq!(cache.lookup_fresh(&bin), None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn dummy_record(run_id: &str, pty_id: &str, key: &str) -> ProfileUpdateRecord {
        ProfileUpdateRecord {
            view: ProfileUpdateView {
                run_id: run_id.to_string(),
                pty_id: pty_id.to_string(),
                profile_name: "claude".to_string(),
                profile_label: "Claude Code".to_string(),
                harness: HarnessKind::Claude,
                binary_path: "/usr/bin/claude".to_string(),
                shared_profiles: vec!["claude".to_string()],
                command_display: "claude update".to_string(),
                state: ProfileUpdateState::Running,
                version_before: Some("2.1.0".to_string()),
                version_after: None,
                warning: None,
                exit_code: None,
                started_at: 100,
                finished_at: None,
            },
            canonical_key: key.to_string(),
            final_output: None,
            output_ready: Arc::new(Notify::new()),
        }
    }

    #[test]
    fn staged_updater_is_an_independent_copy_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("tool.exe");
        std::fs::write(&original, b"before").unwrap();
        let (copy, guard) = stage_updater(&original, dir.path()).unwrap();
        std::fs::write(&original, b"after").unwrap();
        assert_eq!(std::fs::read(&copy).unwrap(), b"before");
        assert_eq!(copy.file_name(), original.file_name());
        drop(guard);
        assert!(!copy.exists());
        assert_eq!(std::fs::read(original).unwrap(), b"after");
    }

    #[test]
    fn update_warnings_survive_either_order_of_eof_and_exit() {
        for eof_first in [true, false] {
            let mgr = ProfileUpdateManager::default();
            mgr.try_claim_run("key", || dummy_record("r", "p", "key"));
            let eof = || {
                mgr.set_final_output(
                    "r",
                    PtyOutputSnapshot {
                        snapshot: bytes::Bytes::new(),
                        truncated: false,
                        cols: 80,
                        rows: 24,
                    },
                    Some("cleanup".into()),
                )
            };
            let exit = || mgr.mark_exited("r", 0, false).unwrap();
            let finished = if eof_first {
                assert!(eof().is_none());
                exit()
            } else {
                exit();
                eof().unwrap()
            };
            assert_eq!(finished.state, ProfileUpdateState::Succeeded);
            assert_eq!(finished.warning.as_deref(), Some("cleanup"));
            let final_view = mgr.set_version_after("r", Some("1.0.0".into())).unwrap();
            assert_eq!(final_view.warning, finished.warning);
        }
    }

    #[test]
    fn try_claim_run_is_atomic_per_binary_until_exited() {
        let mgr = ProfileUpdateManager::default();
        let ClaimRunResult::Claimed(first) =
            mgr.try_claim_run("bin-key", || dummy_record("r1", "p1", "bin-key"))
        else {
            panic!("first claim should succeed");
        };
        assert_eq!(first.run_id, "r1");

        let ClaimRunResult::Existing(second) =
            mgr.try_claim_run("bin-key", || dummy_record("r2", "p2", "bin-key"))
        else {
            panic!("second claim should return existing run");
        };
        assert_eq!(second.run_id, "r1");

        mgr.mark_exited("r1", 0, false);
        let ClaimRunResult::Claimed(third) =
            mgr.try_claim_run("bin-key", || dummy_record("r3", "p3", "bin-key"))
        else {
            panic!("claim should succeed after exit");
        };
        assert_eq!(third.run_id, "r3");
    }

    #[tokio::test]
    async fn replay_snapshot_wakes_promptly_when_final_output_arrives() {
        let mgr = Arc::new(ProfileUpdateManager::default());
        assert!(matches!(
            mgr.try_claim_run("bin-key", || dummy_record("r1", "p1", "bin-key")),
            ClaimRunResult::Claimed(_)
        ));

        let mgr_bg = Arc::clone(&mgr);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(25)).await;
            mgr_bg.set_final_output(
                "r1",
                PtyOutputSnapshot {
                    snapshot: bytes::Bytes::from_static(b"done\n"),
                    truncated: false,
                    cols: 80,
                    rows: 24,
                },
                None,
            );
        });

        let snap = mgr.replay_snapshot("p1").await.expect("snapshot");
        assert_eq!(snap.snapshot.as_ref(), b"done\n");
    }
}
