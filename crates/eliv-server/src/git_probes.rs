//! Git probes behind the Session sidebar's Changes and the rail card's work line (`docs/workspaces.md`).
//!
//! A probe belongs to a repo, not a session: every session, the card and the sidebar asking about the same repo, mode
//! and bases share it, and each session's view (its files marked, a shared checkout narrowed) is applied in memory
//! afterwards. A request is answered by a probe that started at or after it was made, so no change made before a
//! request is missed: a probe already running is waited for, then run once more for everything that queued behind it.
//! At most `MAX_PARALLEL_PROBES` run at once.

use crate::state::AppState;
use eliv_core::git::{self, DiffMode, GitChangesReport, path_norm_key};
use eliv_core::types::SessionRecord;
use eliv_core::workspace::{self, WorkspaceLayout};
use futures_util::future::join_all;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{Mutex as AsyncMutex, Semaphore};

/// Git probes running at once across all repos (each runs two git processes side by side).
const MAX_PARALLEL_PROBES: usize = 4;
/// Probe results kept; past this, those unused for `IDLE_FORGET` are dropped.
const MAX_ENTRIES: usize = 256;
const IDLE_FORGET: Duration = Duration::from_secs(600);

/// One repo to probe.
#[derive(Debug, Clone)]
pub struct RepoProbeSpec {
    pub repo: String,
    /// Labels repos relative to it; in a wrapper also names tasks.
    pub project_root: Option<String>,
    pub layout: WorkspaceLayout,
    pub mode: DiffMode,
    pub bases: Vec<String>,
    /// The base branch of the open pull request from this repo's branch (`PullRequestCache::open_pr_base`).
    pub pr_base: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ProbeKey {
    repo: String,
    project_root: Option<String>,
    layout: WorkspaceLayout,
    mode: DiffMode,
    bases: Vec<String>,
    pr_base: Option<String>,
}

struct Probed {
    started: Instant,
    report: Arc<GitChangesReport>,
}

type Slot = Arc<AsyncMutex<Option<Probed>>>;

pub struct RepoProbes {
    running: Semaphore,
    slots: Mutex<HashMap<ProbeKey, Slot>>,
}

impl Default for RepoProbes {
    fn default() -> Self {
        Self {
            running: Semaphore::new(MAX_PARALLEL_PROBES),
            slots: Mutex::default(),
        }
    }
}

impl RepoProbes {
    /// The repo's changes as of a probe that started at or after `since`, running one only when none did.
    pub async fn probe(
        &self,
        spec: RepoProbeSpec,
        since: Instant,
    ) -> Option<Arc<GitChangesReport>> {
        // A shared wrapper checkout is probed against `HEAD` whatever the mode, so both modes share its probe.
        let mode = match spec.layout {
            WorkspaceLayout::Wrapper => {
                let scope = workspace::wrapper_repo_scope(Path::new(&spec.repo));
                workspace::wrapper_probe_mode(scope, spec.mode)
            }
            WorkspaceLayout::Single => spec.mode,
        };
        let slot = self.slot(ProbeKey {
            repo: path_norm_key(&spec.repo),
            project_root: spec.project_root.as_deref().map(path_norm_key),
            layout: spec.layout,
            mode,
            bases: spec.bases.clone(),
            pr_base: spec.pr_base.clone(),
        });
        let mut held = slot.lock().await;
        if let Some(probed) = held.as_ref()
            && probed.started >= since
        {
            return Some(Arc::clone(&probed.report));
        }
        let _running = self.running.acquire().await.ok()?;
        let started = Instant::now();
        let report = Arc::new(
            tokio::task::spawn_blocking(move || run_probe(&spec, mode))
                .await
                .ok()?,
        );
        *held = Some(Probed {
            started,
            report: Arc::clone(&report),
        });
        Some(report)
    }

    fn slot(&self, key: ProbeKey) -> Slot {
        let mut slots = self.slots.lock().expect("repo probes mutex poisoned");
        if slots.len() >= MAX_ENTRIES && !slots.contains_key(&key) {
            slots.retain(|_, slot| {
                Arc::strong_count(slot) > 1
                    || slot.try_lock().is_ok_and(|probed| {
                        probed
                            .as_ref()
                            .is_some_and(|p| p.started.elapsed() < IDLE_FORGET)
                    })
            });
        }
        Arc::clone(slots.entry(key).or_default())
    }
}

fn run_probe(spec: &RepoProbeSpec, mode: DiffMode) -> GitChangesReport {
    let pr_base = spec.pr_base.as_deref();
    match spec.layout {
        WorkspaceLayout::Wrapper => {
            let root = spec.project_root.as_deref().unwrap_or(&spec.repo);
            workspace::probe_wrapper_repo(&spec.repo, Path::new(root), mode, &spec.bases, pr_base)
        }
        WorkspaceLayout::Single => {
            let label = git::format_repo_label(&spec.repo, spec.project_root.as_deref());
            git::probe_repo_changes(Path::new(&spec.repo), label, mode, &spec.bases, pr_base)
        }
    }
}

/// The base branch of the open pull request from the branch `repo` has checked out (file reads, no process); `None`
/// on a default branch, when detached, or without such a pull request.
pub fn pr_base_for_repo(state: &AppState, repo: &str) -> Option<String> {
    let (slug, branch) = workspace::repo_git_identity(Path::new(repo));
    state.prs.open_pr_base(&slug?, &branch?)
}

/// A session's changes: the reports (uncapped, so callers can total them before `git::cap_files`), the layout, the
/// pull-request base each probed repo was compared against, and (for single-repo workspaces) the branch of `session.cwd`.
pub struct SessionChanges {
    pub layout: WorkspaceLayout,
    pub repos: Vec<GitChangesReport>,
    pub pr_bases: Vec<Option<String>>,
    pub cwd_branch: Option<String>,
}

/// The repos a session's Changes and rail-card probes inspect, paired with how many came from `session_repos` and the
/// index of the starting folder's repo (single-repo layout only).
pub fn session_probe_roots(
    state: &AppState,
    session: &SessionRecord,
    layout: WorkspaceLayout,
) -> (Vec<String>, usize, Option<usize>) {
    let recorded = state.db.list_session_repos(&session.id).unwrap_or_default();
    let mut roots = workspace::session_repo_roots(&recorded);
    let recorded_count = roots.len();
    let mut cwd_index = None;
    if layout == WorkspaceLayout::Single
        && let Some(cwd_repo) = git::find_git_root_fast(Path::new(&session.cwd))
    {
        let cwd_key = path_norm_key(&cwd_repo);
        if let Some(pos) = roots.iter().position(|r| path_norm_key(r) == cwd_key) {
            cwd_index = Some(pos);
        } else {
            cwd_index = Some(roots.len());
            roots.push(cwd_repo);
        }
    }
    (roots, recorded_count, cwd_index)
}

/// What a session's Changes show, as of probes started at or after `since`. In a wrapper: each repo it wrote in, own
/// repos in `mode` (clean own repos kept in `Working` mode), shared checkouts narrowed to its files, empty ones
/// dropped. In a single repo: its repos plus the starting folder's (left out when clean beside others).
pub async fn session_changes(
    state: &AppState,
    session: &SessionRecord,
    mode: DiffMode,
    since: Instant,
) -> SessionChanges {
    let project = state.db.get_project(&session.project_id).ok().flatten();
    let bases = project
        .as_ref()
        .map(|p| p.base_branches.clone())
        .unwrap_or_default();
    let layout = state.layout_of(&session.project_id);
    let project_root = match layout {
        WorkspaceLayout::Wrapper => Some(
            project
                .map(|p| p.root_path)
                .unwrap_or_else(|| session.cwd.clone()),
        ),
        WorkspaceLayout::Single => project.map(|p| p.root_path),
    };
    let (roots, recorded_count, cwd_index) = session_probe_roots(state, session, layout);
    let pr_bases: Vec<Option<String>> = roots.iter().map(|r| pr_base_for_repo(state, r)).collect();
    let specs = roots
        .iter()
        .zip(&pr_bases)
        .map(|(repo, pr_base)| RepoProbeSpec {
            repo: repo.clone(),
            project_root: project_root.clone(),
            layout,
            mode,
            bases: bases.clone(),
            pr_base: pr_base.clone(),
        });
    let probed = join_all(specs.map(|spec| state.git_probes.probe(spec, since))).await;

    let touched: HashSet<String> = state
        .db
        .list_session_touched_paths(&session.id)
        .unwrap_or_default()
        .into_iter()
        .map(|p| path_norm_key(&p))
        .collect();
    let mut repos = Vec::new();
    let mut cwd_branch = None;
    for (index, report) in probed.into_iter().enumerate() {
        let Some(report) = report else { continue };
        if cwd_index == Some(index) {
            cwd_branch = report.branch.clone();
        }
        match layout {
            WorkspaceLayout::Wrapper => repos.extend(workspace::session_view(&report, &touched, mode)),
            WorkspaceLayout::Single => {
                let starting_folder_only = index >= recorded_count;
                if starting_folder_only && recorded_count > 0 && report.files.is_empty() {
                    continue;
                }
                let mut view = (*report).clone();
                git::mark_touched(&mut view, &touched);
                repos.push(view);
            }
        }
    }
    SessionChanges {
        layout,
        repos,
        pr_bases,
        cwd_branch,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn temp_repo() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("eliv-probes-{}", ulid::Ulid::new()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = Command::new("git")
            .args(["init", "-q", "-b", "master"])
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(out.status.success());
        dir
    }

    fn spec(repo: &Path) -> RepoProbeSpec {
        RepoProbeSpec {
            repo: repo.to_string_lossy().into_owned(),
            project_root: None,
            layout: WorkspaceLayout::Single,
            mode: DiffMode::Working,
            bases: Vec::new(),
            pr_base: None,
        }
    }

    #[tokio::test]
    async fn a_probe_is_reused_until_a_request_comes_after_it_started() {
        let dir = temp_repo();
        let probes = RepoProbes::default();
        let before = Instant::now();
        let first = probes.probe(spec(&dir), before).await.expect("probe");
        assert!(first.files.is_empty());

        // Asked again as of a moment before it started: the same probe answers.
        let again = probes.probe(spec(&dir), before).await.expect("probe");
        assert!(Arc::ptr_eq(&first, &again));

        // A change, then a request made after it: a new probe sees it.
        std::fs::write(dir.join("new.txt"), "a\n").unwrap();
        let after = probes.probe(spec(&dir), Instant::now()).await.expect("probe");
        assert!(!Arc::ptr_eq(&first, &after));
        assert_eq!(after.files.len(), 1);

        // Concurrent requests made together share one probe.
        let now = Instant::now();
        let (a, b) = tokio::join!(probes.probe(spec(&dir), now), probes.probe(spec(&dir), now));
        assert!(Arc::ptr_eq(&a.expect("a"), &b.expect("b")));
        let _ = std::fs::remove_dir_all(dir);
    }
}
