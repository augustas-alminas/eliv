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
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};
use tokio::sync::{Notify, Semaphore};

const VERSION_PROBE_TIMEOUT: Duration = Duration::from_secs(4);
/// Batch shims (like `pi.cmd`) rarely change mtime when their underlying package updates, so
/// their cached version expires after a short soft TTL (explicit Refresh/Update always bypasses).
const SHIM_CACHE_TTL: Duration = Duration::from_secs(300);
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

#[derive(Debug, Clone, Copy)]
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
    in_flight: Mutex<HashSet<String>>,
    epochs: Mutex<HashMap<String, u64>>,
    permits: Arc<Semaphore>,
}

impl Default for BinaryVersionCache {
    fn default() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            in_flight: Mutex::new(HashSet::new()),
            epochs: Mutex::new(HashMap::new()),
            permits: Arc::new(Semaphore::new(MAX_CONCURRENT_PROBES)),
        }
    }
}

impl BinaryVersionCache {
    /// Pure in-memory lookup (zero syscalls) for hot paths like `/api/bootstrap` and `/api/profiles`.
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
    /// (and soft TTL for batch shims), or `None` when a fresh `--version` probe is needed.
    pub fn lookup_fresh(&self, path: &FsPath) -> Option<Option<String>> {
        let key = canonical_binary_key(path);
        let stamp = read_file_stamp(path)?;
        let entries = self.entries.lock().expect("binary versions mutex poisoned");
        let entry = entries.get(&key)?;
        if entry.file_len != stamp.file_len || entry.modified_ms != stamp.modified_ms {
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
        self.entries
            .lock()
            .expect("binary versions mutex poisoned")
            .remove(&key);
    }

    fn claim_probe(&self, key: &str) -> bool {
        self.in_flight
            .lock()
            .expect("binary probe in-flight mutex poisoned")
            .insert(key.to_string())
    }

    fn release_probe(&self, key: &str) {
        self.in_flight
            .lock()
            .expect("binary probe in-flight mutex poisoned")
            .remove(key);
    }

    pub fn is_probing(&self, key: &str) -> bool {
        self.in_flight
            .lock()
            .expect("binary probe in-flight mutex poisoned")
            .contains(key)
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

/// Manages ephemeral, non-persisted PTY runs for updating harness CLIs.
#[derive(Default)]
pub struct ProfileUpdateManager {
    runs: Mutex<HashMap<String, ProfileUpdateRecord>>,
    by_pty: Mutex<HashMap<String, String>>,
    active_by_binary: Mutex<HashMap<String, String>>,
}

impl ProfileUpdateManager {
    pub fn list_views(&self) -> Vec<ProfileUpdateView> {
        self.prune_stale();
        let mut list: Vec<ProfileUpdateView> = self
            .runs
            .lock()
            .expect("profile updates mutex poisoned")
            .values()
            .map(|r| r.view.clone())
            .collect();
        list.sort_by(|a, b| b.started_at.cmp(&a.started_at));
        list
    }

    /// Returns the captured final PTY scrollback for a finished update run so WebSockets connecting
    /// right after a fast exit still receive the full replay before closing.
    pub async fn replay_snapshot(&self, pty_id: &str) -> Option<PtyOutputSnapshot> {
        let (run_id, existing, notify) = {
            let run_id = self
                .by_pty
                .lock()
                .expect("profile update by_pty mutex poisoned")
                .get(pty_id)
                .cloned()?;
            let runs = self.runs.lock().expect("profile updates mutex poisoned");
            let rec = runs.get(&run_id)?;
            if let Some(snap) = &rec.final_output {
                return Some(snap.clone());
            }
            (run_id, None::<PtyOutputSnapshot>, Arc::clone(&rec.output_ready))
        };
        if existing.is_some() {
            return existing;
        }
        let _ = tokio::time::timeout(Duration::from_millis(250), notify.notified()).await;
        self.runs
            .lock()
            .expect("profile updates mutex poisoned")
            .get(&run_id)
            .and_then(|r| r.final_output.clone())
    }

    fn active_run_for_binary(&self, canonical_key: &str) -> Option<ProfileUpdateView> {
        let run_id = self
            .active_by_binary
            .lock()
            .expect("active binary updates mutex poisoned")
            .get(canonical_key)
            .cloned()?;
        self.runs
            .lock()
            .expect("profile updates mutex poisoned")
            .get(&run_id)
            .map(|r| r.view.clone())
    }

    fn insert_run(&self, rec: ProfileUpdateRecord) {
        self.prune_stale();
        let run_id = rec.view.run_id.clone();
        let pty_id = rec.view.pty_id.clone();
        let key = rec.canonical_key.clone();
        self.runs
            .lock()
            .expect("profile updates mutex poisoned")
            .insert(run_id.clone(), rec);
        self.by_pty
            .lock()
            .expect("profile update by_pty mutex poisoned")
            .insert(pty_id, run_id.clone());
        self.active_by_binary
            .lock()
            .expect("active binary updates mutex poisoned")
            .insert(key, run_id);
    }

    fn mark_exited(&self, run_id: &str, exit_code: i32, killed: bool) -> Option<ProfileUpdateView> {
        let mut runs = self.runs.lock().expect("profile updates mutex poisoned");
        let rec = runs.get_mut(run_id)?;
        rec.view.state = if killed {
            ProfileUpdateState::Cancelled
        } else if exit_code == 0 {
            ProfileUpdateState::Succeeded
        } else {
            ProfileUpdateState::Failed
        };
        rec.view.exit_code = Some(exit_code);
        rec.view.finished_at = Some(now_ms());
        let key = rec.canonical_key.clone();
        let view = rec.view.clone();
        drop(runs);
        let mut active = self
            .active_by_binary
            .lock()
            .expect("active binary updates mutex poisoned");
        if active.get(&key).is_some_and(|id| id == run_id) {
            active.remove(&key);
        }
        Some(view)
    }

    fn set_version_after(&self, run_id: &str, version: Option<String>) -> Option<ProfileUpdateView> {
        let mut runs = self.runs.lock().expect("profile updates mutex poisoned");
        let rec = runs.get_mut(run_id)?;
        rec.view.version_after = version;
        Some(rec.view.clone())
    }

    fn set_final_output(&self, run_id: &str, snapshot: PtyOutputSnapshot) {
        let notify = {
            let mut runs = self.runs.lock().expect("profile updates mutex poisoned");
            let Some(rec) = runs.get_mut(run_id) else {
                return;
            };
            rec.final_output = Some(snapshot);
            Arc::clone(&rec.output_ready)
        };
        notify.notify_waiters();
    }

    fn remove_run(&self, run_id: &str) -> Option<(String, String, bool)> {
        let rec = self
            .runs
            .lock()
            .expect("profile updates mutex poisoned")
            .remove(run_id)?;
        self.by_pty
            .lock()
            .expect("profile update by_pty mutex poisoned")
            .remove(&rec.view.pty_id);
        let mut active = self
            .active_by_binary
            .lock()
            .expect("active binary updates mutex poisoned");
        if active.get(&rec.canonical_key).is_some_and(|id| id == run_id) {
            active.remove(&rec.canonical_key);
        }
        Some((
            rec.view.pty_id,
            rec.canonical_key,
            rec.view.state == ProfileUpdateState::Running,
        ))
    }

    fn get_view(&self, run_id: &str) -> Option<ProfileUpdateView> {
        self.runs
            .lock()
            .expect("profile updates mutex poisoned")
            .get(run_id)
            .map(|r| r.view.clone())
    }

    fn prune_stale(&self) {
        let cutoff = now_ms() - FINISHED_RUN_TTL_MS;
        let mut doomed: Vec<(String, String)> = Vec::new();
        {
            let runs = self.runs.lock().expect("profile updates mutex poisoned");
            let mut finished: Vec<(&String, i64, &String)> = runs
                .iter()
                .filter(|(_, r)| r.view.state != ProfileUpdateState::Running)
                .map(|(id, r)| (id, r.view.finished_at.unwrap_or(r.view.started_at), &r.view.pty_id))
                .collect();
            finished.sort_by_key(|(_, ts, _)| *ts);
            let excess = finished.len().saturating_sub(MAX_RETAINED_RUNS);
            for (idx, (id, ts, pty_id)) in finished.into_iter().enumerate() {
                if idx < excess || ts < cutoff {
                    doomed.push((id.clone(), pty_id.clone()));
                }
            }
        }
        if doomed.is_empty() {
            return;
        }
        let mut runs = self.runs.lock().expect("profile updates mutex poisoned");
        let mut by_pty = self
            .by_pty
            .lock()
            .expect("profile update by_pty mutex poisoned");
        for (id, pty_id) in doomed {
            runs.remove(&id);
            by_pty.remove(&pty_id);
        }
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
        if state.binary_versions.is_probing(&key) {
            probing_profiles.extend(names);
            continue;
        }
        if !state.binary_versions.claim_probe(&key) {
            probing_profiles.extend(names);
            continue;
        }
        probing_profiles.extend(names);
        spawn_binary_probe(Arc::clone(state), key, harness, path, env, None);
    }
    probing_profiles.sort();
    probing_profiles.dedup();
    probing_profiles
}

/// Schedules a single binary probe (used on cold session spawn to backfill `spawned_version` with
/// zero spawn latency). Guards against racing with an update via `binary_epoch`.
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
    if !state.binary_versions.claim_probe(&key) {
        return;
    }
    spawn_binary_probe(
        Arc::clone(state),
        key,
        harness,
        program,
        env,
        Some((session_id, epoch)),
    );
}

fn spawn_binary_probe(
    state: Arc<AppState>,
    key: String,
    harness: HarnessKind,
    path: PathBuf,
    env: BTreeMap<String, String>,
    session_backfill: Option<(String, u64)>,
) {
    tokio::spawn(async move {
        let permit = state.binary_versions.permits.clone().acquire_owned().await;
        let probe_path = path.clone();
        let version = tokio::task::spawn_blocking(move || {
            probe_binary_version(harness, &probe_path, &env, VERSION_PROBE_TIMEOUT)
        })
        .await
        .ok()
        .flatten();
        drop(permit);

        state.binary_versions.store(key.clone(), &path, version.clone());
        state.binary_versions.release_probe(&key);
        broadcast_versions_for_binary(&state, &key, version.clone());

        if let Some((session_id, expected_epoch)) = session_backfill
            && let Some(ver) = version
            && state.binary_versions.binary_epoch(&key) == expected_epoch
            && state.pty.is_alive(&session_id)
        {
            state.set_session_spawned_version_if_unset(&session_id, ver);
            if let Ok(Some(record)) = state.db.get_session(&session_id) {
                state.broadcast(ServerEvent::SessionUpsert {
                    session: state.session_view(record),
                });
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
    let Some((spec, command_display)) = provider_for(profile.harness).build_update_spec(&profile, &cwd)
    else {
        return Err(ApiError::bad_request(format!(
            "Harness '{}' does not support in-app updates",
            profile.harness.as_str()
        )));
    };

    let program_path = PathBuf::from(&resolved_path);
    let canonical_key = canonical_binary_key(&program_path);

    // Idempotent per canonical binary: if an update is already running for this executable (e.g.
    // started via `claude` and clicked again via `claude-api`), return the live run instead of
    // racing two installers on the same binary.
    if let Some(existing) = state.profile_updates.active_run_for_binary(&canonical_key) {
        return Ok((StatusCode::OK, Json(existing)));
    }

    let all_profiles = state.profiles_map();
    let shared_profiles = profiles_sharing_binary(&all_profiles, &canonical_key);
    let version_before = state.binary_versions.peek_by_key(&canonical_key);
    state.binary_versions.bump_binary_epoch(&canonical_key);

    let run_id = format!("upd-{}", ulid::Ulid::new());
    let pty_id = format!("upd-pty-{}", ulid::Ulid::new());
    let profile_label = profile
        .label
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| name.clone());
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
        exit_code: None,
        started_at: now_ms(),
        finished_at: None,
    };

    state.profile_updates.insert_run(ProfileUpdateRecord {
        view: view.clone(),
        canonical_key: canonical_key.clone(),
        final_output: None,
        output_ready: Arc::new(Notify::new()),
    });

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
            if let Some(updated) =
                exit_state
                    .profile_updates
                    .mark_exited(&exit_run_id, info.exit_code, info.killed)
            {
                exit_state.broadcast(ServerEvent::ProfileUpdateChanged { update: updated });
            }
            // Invalidate the stat cache and re-probe `--version` off the exit-watcher thread.
            exit_state.binary_versions.invalidate(&exit_program);
            exit_state.binary_versions.bump_binary_epoch(&exit_key);
            let probe_state = Arc::clone(&exit_state);
            rt_handle.spawn(async move {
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
                probe_state
                    .binary_versions
                    .store(exit_key.clone(), &exit_program, new_ver.clone());
                broadcast_versions_for_binary(&probe_state, &exit_key, new_ver.clone());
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
            eof_state
                .profile_updates
                .set_final_output(&eof_run_id, snapshot);
        },
    ) {
        let _ = state.profile_updates.remove_run(&run_id);
        return Err(ApiError::internal(format!(
            "Failed to launch updater PTY: {err}"
        )));
    }

    state.broadcast(ServerEvent::ProfileUpdateChanged {
        update: view.clone(),
    });
    Ok((StatusCode::CREATED, Json(view)))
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
}
