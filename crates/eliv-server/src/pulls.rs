//! Pull request indexing and matching (`docs/workspaces.md` §5).
//!
//! One GraphQL search per GitHub owner fetches the user's open pull requests (with branch, checks rollup and review
//! decision) and matches them to sessions using persisted SQLite metadata (`session_repos` slug/branch and
//! `session_pr_links`), so every session surface (rail cards, hover, Overview and Session sidebar) reads from a single
//! `SessionView.prs` model. Opening a session's sidebar still queries `gh` for that session to include merged/closed
//! PRs and other authors' PRs mentioned in the transcript. Read-only.

use crate::state::AppState;
use eliv_core::db::SessionRepoRecord;
use eliv_core::github::{self, GhStatus};
use eliv_core::types::{PullRequest, ServerEvent, SessionRecord};
use eliv_core::workspace::{self, WorkspaceLayout};
use futures_util::future::join_all;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};
use tokio::sync::Semaphore;

/// `gh auth status` asks GitHub, so its answer is kept this long.
const GH_STATUS_TTL: Duration = Duration::from_secs(600);
/// `gh` processes running at once, across all sessions.
const GH_PARALLEL: usize = 4;
/// Transcript links looked up per per-session refresh, the most recently mentioned first.
const MAX_LINKS: usize = 5;
/// Pull requests kept per session.
const MAX_PRS: usize = 10;
/// GitHub owners searched for the user's open pull requests (one GraphQL call each).
const MAX_OWNERS: usize = 8;
/// Search results asked for per owner, and open pull requests kept in all.
const OPEN_SEARCH_LIMIT: usize = 100;
const MAX_OPEN_PRS: usize = 100;
/// A project's GitHub repos (a bounded folder walk in a wrapper) are looked up again after this long.
const PROJECT_REPOS_TTL: Duration = Duration::from_secs(600);
/// Maximum unscanned transcripts indexed in one background pass (newest active first; cursors persist in SQLite).
const MAX_INDEX_SESSIONS: usize = 300;
/// Sessions indexed per SQLite commit + match tick so recent sessions light up within a second.
const INDEX_BATCH_SIZE: usize = 10;

/// A project's GitHub repos as last looked up: when, for which layout, and the `owner/name` slugs.
type CachedSlugs = (Instant, WorkspaceLayout, Vec<String>);

/// What asked for a refresh, which sets how fresh the last fetch may be before it is repeated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrRefresh {
    /// A surface showing pull requests is open.
    Viewed,
    /// The session's turn ended; it may just have opened a pull request.
    TurnEnded,
    /// The user pressed refresh.
    Forced,
}

impl PrRefresh {
    fn max_age(self) -> Duration {
        match self {
            Self::Viewed => Duration::from_secs(120),
            Self::TurnEnded => Duration::from_secs(30),
            Self::Forced => Duration::ZERO,
        }
    }
}

pub struct PullRequestCache {
    /// Per-session fetched PRs (includes merged/closed and referenced PRs).
    session_prs: Mutex<HashMap<String, Vec<PullRequest>>>,
    /// Open authored PRs matched from the GraphQL feed, keyed by session ID.
    matched_prs: Mutex<HashMap<String, Vec<PullRequest>>>,
    fetched_at: Mutex<HashMap<String, Instant>>,
    in_flight: Mutex<HashSet<String>>,
    gh: Mutex<Option<(Instant, GhStatus)>>,
    gh_slots: Semaphore,
    /// Latest GraphQL open PRs across registered projects' repos, when fetched, and whether a fetch is running.
    open_feed: Mutex<(Vec<PullRequest>, Option<Instant>, bool)>,
    project_slugs: Mutex<HashMap<String, CachedSlugs>>,
    index_running: AtomicBool,
}

impl Default for PullRequestCache {
    fn default() -> Self {
        Self {
            session_prs: Mutex::default(),
            matched_prs: Mutex::default(),
            fetched_at: Mutex::default(),
            in_flight: Mutex::default(),
            gh: Mutex::default(),
            gh_slots: Semaphore::new(GH_PARALLEL),
            open_feed: Mutex::default(),
            project_slugs: Mutex::default(),
            index_running: AtomicBool::new(false),
        }
    }
}

impl PullRequestCache {
    /// Merged pull requests for one session: fresh GraphQL open-PR matches combined with per-session fetches.
    pub fn for_session(&self, session_id: &str) -> Vec<PullRequest> {
        let matched = self
            .matched_prs
            .lock()
            .expect("pr cache mutex poisoned")
            .get(session_id)
            .cloned()
            .unwrap_or_default();
        let fetched = self
            .session_prs
            .lock()
            .expect("pr cache mutex poisoned")
            .get(session_id)
            .cloned()
            .unwrap_or_default();
        merge_session_prs(matched, fetched)
    }

    /// The base branch of the open (or draft) pull request whose head is `branch` in `slug`, the most recently updated
    /// one when several are open: GitHub's own answer to what Branch mode compares that branch against.
    pub fn open_pr_base(&self, slug: &str, branch: &str) -> Option<String> {
        let is_head = |pr: &&PullRequest| {
            is_active_pr(pr)
                && pr.base_branch.is_some()
                && pr.head_branch == branch
                && pr.repo.eq_ignore_ascii_case(slug)
        };
        let mut found: Vec<PullRequest> = self
            .open_feed
            .lock()
            .expect("pr cache mutex poisoned")
            .0
            .iter()
            .filter(is_head)
            .cloned()
            .collect();
        found.extend(
            self.session_prs
                .lock()
                .expect("pr cache mutex poisoned")
                .values()
                .flatten()
                .filter(is_head)
                .cloned(),
        );
        found
            .into_iter()
            .max_by(|a, b| a.updated_at.cmp(&b.updated_at))
            .and_then(|pr| pr.base_branch)
    }

    fn claim(&self, session_id: &str, why: PrRefresh) -> bool {
        let fresh = self
            .fetched_at
            .lock()
            .expect("pr cache mutex poisoned")
            .get(session_id)
            .is_some_and(|at| at.elapsed() < why.max_age());
        if fresh {
            return false;
        }
        self.in_flight
            .lock()
            .expect("pr cache mutex poisoned")
            .insert(session_id.to_string())
    }

    fn finish(&self, session_id: &str) {
        self.in_flight
            .lock()
            .expect("pr cache mutex poisoned")
            .remove(session_id);
        self.fetched_at
            .lock()
            .expect("pr cache mutex poisoned")
            .insert(session_id.to_string(), Instant::now());
    }

    fn cached_open_feed(&self) -> (Vec<PullRequest>, bool) {
        let open = self.open_feed.lock().expect("pr cache mutex poisoned");
        (open.0.clone(), open.1.is_some())
    }

    fn open_feed_urls(&self) -> HashSet<String> {
        self.open_feed
            .lock()
            .expect("pr cache mutex poisoned")
            .0
            .iter()
            .map(|pr| pr.url.clone())
            .collect()
    }

    fn claim_open(&self, why: PrRefresh) -> bool {
        let mut open = self.open_feed.lock().expect("pr cache mutex poisoned");
        let fresh = open.1.is_some_and(|at| at.elapsed() < why.max_age());
        if fresh || open.2 {
            return false;
        }
        open.2 = true;
        true
    }

    /// Clears the open-feed freshness timestamp so the next refresh (e.g. after adding a project) queries GitHub.
    pub fn invalidate_open_feed(&self) {
        let mut open = self.open_feed.lock().expect("pr cache mutex poisoned");
        open.1 = None;
    }

    fn finish_open(&self, prs: Option<Vec<PullRequest>>) -> Option<Vec<PullRequest>> {
        let mut open = self.open_feed.lock().expect("pr cache mutex poisoned");
        open.1 = Some(Instant::now());
        open.2 = false;
        if let Some(prs) = prs {
            open.0 = prs.clone();
            Some(prs)
        } else {
            None
        }
    }

    /// Replaces `matched_prs`, clears stale open PRs from `session_prs` that disappeared from the open feed, and
    /// returns the IDs of sessions whose merged `for_session` output changed.
    fn apply_open_matches(&self, new_matches: HashMap<String, Vec<PullRequest>>) -> Vec<String> {
        let mut matched_map = self.matched_prs.lock().expect("pr cache mutex poisoned");
        let mut fetched_map = self.session_prs.lock().expect("pr cache mutex poisoned");

        let mut affected: HashSet<String> = HashSet::new();
        affected.extend(matched_map.keys().cloned());
        affected.extend(new_matches.keys().cloned());

        let mut changed = Vec::new();
        for sid in affected {
            let old_matched = matched_map.get(&sid).cloned().unwrap_or_default();
            let old_fetched = fetched_map.get(&sid).cloned().unwrap_or_default();
            let before = merge_session_prs(old_matched.clone(), old_fetched.clone());

            let next_matched = new_matches.get(&sid).cloned().unwrap_or_default();
            let next_urls: HashSet<&str> = next_matched.iter().map(|p| p.url.as_str()).collect();
            let dropped_urls: HashSet<&str> = old_matched
                .iter()
                .map(|p| p.url.as_str())
                .filter(|u| !next_urls.contains(u))
                .collect();

            if !dropped_urls.is_empty()
                && let Some(fetched) = fetched_map.get_mut(&sid)
            {
                fetched.retain(|pr| {
                    !(dropped_urls.contains(pr.url.as_str()) && is_active_pr(pr))
                });
                if fetched.is_empty() {
                    fetched_map.remove(&sid);
                }
            }

            if next_matched.is_empty() {
                matched_map.remove(&sid);
            } else {
                matched_map.insert(sid.clone(), next_matched.clone());
            }

            let next_fetched = fetched_map.get(&sid).cloned().unwrap_or_default();
            let after = merge_session_prs(next_matched, next_fetched);
            if before != after {
                changed.push(sid);
            }
        }
        changed
    }

    /// Stores a session's per-session fetched PRs; `true` when the merged `for_session` result changed.
    fn store_fetched(&self, session_id: &str, prs: Vec<PullRequest>) -> bool {
        let matched = self
            .matched_prs
            .lock()
            .expect("pr cache mutex poisoned")
            .get(session_id)
            .cloned()
            .unwrap_or_default();
        let mut fetched_map = self.session_prs.lock().expect("pr cache mutex poisoned");
        let before = merge_session_prs(
            matched.clone(),
            fetched_map.get(session_id).cloned().unwrap_or_default(),
        );
        if prs.is_empty() {
            fetched_map.remove(session_id);
        } else {
            fetched_map.insert(session_id.to_string(), prs.clone());
        }
        let after = merge_session_prs(matched, prs);
        before != after
    }
}

/// Starts a background refresh of one session's pull requests; `false` when one runs already or the last is fresh
/// enough for `why`. Results reach clients as `session.upsert`.
pub fn spawn_pr_refresh(state: &Arc<AppState>, session_id: String, why: PrRefresh) -> bool {
    if !state.prs.claim(&session_id, why) {
        return false;
    }
    let state = Arc::clone(state);
    tokio::spawn(async move {
        refresh_session(&state, &session_id).await;
        state.prs.finish(&session_id);
    });
    true
}

/// Starts a background GraphQL fetch of the user's open pull requests across registered projects' repos and matches
/// them to sessions; `false` when a fetch runs already or the last is fresh enough for `why`.
pub fn spawn_open_pr_refresh(state: &Arc<AppState>, why: PrRefresh) -> bool {
    if !state.prs.claim_open(why) {
        return false;
    }
    let state = Arc::clone(state);
    tokio::spawn(async move {
        let fetched = fetch_open_feed(&state).await;
        if let Some(feed) = state.prs.finish_open(fetched) {
            apply_feed_matches(&state, &feed).await;
        }
        if index_unscanned_transcripts(&state).await > 0 {
            let (feed, has_feed) = state.prs.cached_open_feed();
            if has_feed {
                apply_feed_matches(&state, &feed).await;
            }
        }
    });
    true
}

/// Indexes unscanned transcripts and re-matches cached open PRs (or starts a fetch if the feed has not run yet).
/// Called after importing sessions or manually tracking a worktree/repo.
pub fn spawn_reindex_and_match(state: &Arc<AppState>) {
    let state = Arc::clone(state);
    tokio::spawn(async move {
        let (_, has_feed) = state.prs.cached_open_feed();
        if !has_feed {
            spawn_open_pr_refresh(&state, PrRefresh::Viewed);
        }
        let indexed = index_unscanned_transcripts(&state).await;
        let (feed, has_feed) = state.prs.cached_open_feed();
        if has_feed && (indexed > 0 || !feed.is_empty()) {
            apply_feed_matches(&state, &feed).await;
        }
    });
}

/// Fetches the GraphQL open-PR feed immediately on startup (matching persisted SQLite metadata in <1s on restarts),
/// then indexes any unscanned recent transcripts in the background and re-matches if new sessions were indexed.
pub fn spawn_startup_refresh(state: &Arc<AppState>) {
    let state = Arc::clone(state);
    tokio::spawn(async move {
        if gh_ready(&state).await && state.prs.claim_open(PrRefresh::Forced) {
            let fetched = fetch_open_feed(&state).await;
            if let Some(feed) = state.prs.finish_open(fetched) {
                apply_feed_matches(&state, &feed).await;
            }
        }
        if index_unscanned_transcripts(&state).await > 0 {
            let (feed, has_feed) = state.prs.cached_open_feed();
            if has_feed {
                apply_feed_matches(&state, &feed).await;
            }
        }
    });
}

struct ProjectRepoIndex {
    /// Lowercase `owner/name` → non-archived project IDs holding that repo.
    projects_of: HashMap<String, Vec<String>>,
    /// Project ID → lowercase `owner/name` of its root repo (for single-repo branch matching).
    root_slugs: HashMap<String, String>,
    /// Project ID → effective layout.
    layouts: HashMap<String, WorkspaceLayout>,
    /// Distinct GitHub owners to query via GraphQL (capped at `MAX_OWNERS`).
    owners: Vec<String>,
}

async fn project_repo_index(state: &AppState) -> ProjectRepoIndex {
    let projects: Vec<(String, String, WorkspaceLayout)> = state
        .db
        .list_projects(false)
        .unwrap_or_default()
        .into_iter()
        .map(|p| {
            let layout = state.layout_of(&p.id);
            (p.id, p.root_path, layout)
        })
        .collect();

    let mut slugs: Vec<(String, Vec<String>)> = Vec::new();
    let mut stale: Vec<(String, String, WorkspaceLayout)> = Vec::new();
    let mut layouts: HashMap<String, WorkspaceLayout> = HashMap::new();
    let mut project_roots: Vec<(String, String)> = Vec::new();
    {
        let cache = state
            .prs
            .project_slugs
            .lock()
            .expect("pr cache mutex poisoned");
        for (id, root, layout) in projects {
            layouts.insert(id.clone(), layout);
            project_roots.push((id.clone(), root.clone()));
            match cache.get(&id) {
                Some((at, cached_layout, cached))
                    if at.elapsed() < PROJECT_REPOS_TTL && *cached_layout == layout =>
                {
                    slugs.push((id, cached.clone()));
                }
                _ => stale.push((id, root, layout)),
            }
        }
    }

    let fresh = tokio::task::spawn_blocking(move || {
        stale
            .into_iter()
            .map(|(id, root, layout)| {
                let found = workspace::project_github_slugs(Path::new(&root), layout);
                (id, layout, found)
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();

    {
        let mut cache = state
            .prs
            .project_slugs
            .lock()
            .expect("pr cache mutex poisoned");
        for (id, layout, found) in fresh {
            cache.insert(id.clone(), (Instant::now(), layout, found.clone()));
            slugs.push((id, found));
        }
    }

    let root_slugs: HashMap<String, String> = tokio::task::spawn_blocking(move || {
        project_roots
            .into_iter()
            .filter_map(|(id, root)| {
                let url = workspace::origin_url_fast(Path::new(&root))?;
                let slug = github::github_slug(&url)?;
                Some((id, slug.to_ascii_lowercase()))
            })
            .collect()
    })
    .await
    .unwrap_or_default();

    let mut projects_of: HashMap<String, Vec<String>> = HashMap::new();
    let mut owners: Vec<String> = Vec::new();
    let mut add_slug = |project_id: &str, slug: &str| {
        let key = slug.to_ascii_lowercase();
        let owner = key.split('/').next().unwrap_or_default().to_string();
        if !owner.is_empty() && !owners.contains(&owner) {
            owners.push(owner);
        }
        let ids = projects_of.entry(key).or_default();
        if !ids.iter().any(|existing| existing == project_id) {
            ids.push(project_id.to_string());
        }
    };

    for (project_id, project_slugs) in &slugs {
        for slug in project_slugs {
            add_slug(project_id, slug);
        }
    }

    // Also include slugs already persisted on session_repos for active projects so large wrappers (>40 nested repos)
    // still discover every GitHub repo their sessions worked in.
    if let (Ok(sessions), Ok(repos)) = (state.db.list_sessions(None), state.db.list_all_session_repos()) {
        let session_project: HashMap<String, String> = sessions
            .into_iter()
            .filter(|s| layouts.contains_key(&s.project_id))
            .map(|s| (s.id, s.project_id))
            .collect();
        for rec in repos {
            if let (Some(slug), Some(pid)) = (rec.repo_slug.as_deref(), session_project.get(&rec.session_id)) {
                add_slug(pid, slug);
            }
        }
    }

    owners.truncate(MAX_OWNERS);
    ProjectRepoIndex {
        projects_of,
        root_slugs,
        layouts,
        owners,
    }
}

fn owner_of(pr: &PullRequest) -> &str {
    pr.repo.split('/').next().unwrap_or_default()
}

/// One GraphQL search per GitHub owner of the projects' repos, kept to those repos. An owner whose search fails keeps
/// its previous results. `None` without `gh` or a login.
async fn fetch_open_feed(state: &Arc<AppState>) -> Option<Vec<PullRequest>> {
    if !gh_ready(state).await {
        return None;
    }
    let index = project_repo_index(state).await;
    let results = join_all(index.owners.into_iter().map(|owner| async move {
        let _slot = state.prs.gh_slots.acquire().await.ok();
        let query = owner.clone();
        let found =
            tokio::task::spawn_blocking(move || github::search_open_prs(&query, OPEN_SEARCH_LIMIT))
                .await
                .ok()
                .flatten();
        (owner, found)
    }))
    .await;

    let (previous, _) = state.prs.cached_open_feed();
    let mut prs: Vec<PullRequest> = Vec::new();
    let mut seen_urls: HashSet<String> = HashSet::new();
    for (owner, found) in results {
        let Some(found) = found else {
            for pr in previous
                .iter()
                .filter(|pr| owner_of(pr).eq_ignore_ascii_case(&owner))
            {
                if seen_urls.insert(pr.url.clone()) {
                    prs.push(pr.clone());
                }
            }
            continue;
        };
        for pr in found {
            if index.projects_of.contains_key(&pr.repo.to_ascii_lowercase())
                && seen_urls.insert(pr.url.clone())
            {
                prs.push(pr);
            }
        }
    }
    prs.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    prs.truncate(MAX_OPEN_PRS);
    Some(prs)
}

async fn apply_feed_matches(state: &Arc<AppState>, feed: &[PullRequest]) {
    let index = project_repo_index(state).await;
    let sessions = state.db.list_sessions(None).unwrap_or_default();
    let session_repos = state.db.list_all_session_repos().unwrap_or_default();
    let session_pr_links = state.db.list_all_session_pr_links().unwrap_or_default();

    let matches = match_open_prs_to_sessions(
        feed,
        &index.projects_of,
        &index.root_slugs,
        &index.layouts,
        &sessions,
        &session_repos,
        &session_pr_links,
    );
    let changed_ids = state.prs.apply_open_matches(matches);
    broadcast_session_pr_changes(state, &changed_ids);
}

fn broadcast_session_pr_changes(state: &Arc<AppState>, changed_ids: &[String]) {
    if changed_ids.is_empty() {
        return;
    }
    for sid in changed_ids {
        state.reprobe_if_pr_bases_changed(sid);
    }
    if changed_ids.len() > 20 {
        state.broadcast(ServerEvent::SessionsRefresh);
        return;
    }
    for sid in changed_ids {
        if let Ok(Some(record)) = state.db.get_session(sid) {
            state.broadcast(ServerEvent::SessionUpsert {
                session: state.session_view(record),
            });
        }
    }
}

/// Backfills missing `(repo_slug, branch)` metadata on `session_repos` and streams unscanned recent transcripts once
/// to populate `session_repos` + `session_pr_links` in SQLite. Unchanged transcripts are skipped via persisted
/// `(file_len, mtime_ms)` cursors. Returns how many sessions were newly indexed.
async fn index_unscanned_transcripts(state: &Arc<AppState>) -> usize {
    if state
        .prs
        .index_running
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return 0;
    }
    struct Guard<'a>(&'a AtomicBool);
    impl Drop for Guard<'_> {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }
    let _guard = Guard(&state.prs.index_running);

    backfill_session_repo_identities(state).await;

    let active_projects: HashSet<String> = state
        .db
        .list_projects(false)
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.id)
        .collect();
    let sessions = state.db.list_sessions(None).unwrap_or_default();
    let cursors = state.db.list_transcript_scan_cursors().unwrap_or_default();

    let candidates: Vec<(SessionRecord, Option<eliv_core::config::ProfileConfig>)> = sessions
        .into_iter()
        .filter(|s| active_projects.contains(&s.project_id))
        .map(|s| {
            let profile = state.profile_config(&s.profile_name);
            (s, profile)
        })
        .collect();

    // Filter to unscanned sessions (cheap metadata stat only) before streaming in small incremental batches.
    let pending: Vec<(SessionRecord, std::path::PathBuf, i64, i64)> =
        tokio::task::spawn_blocking(move || {
            let mut out = Vec::new();
            for (session, profile) in candidates {
                if out.len() >= MAX_INDEX_SESSIONS {
                    break;
                }
                let Some(path) = eliv_providers::resolve_transcript_path(&session, profile.as_ref())
                else {
                    continue;
                };
                let Some((file_len, mtime_ms)) = file_cursor(&path) else {
                    continue;
                };
                if cursors.get(&session.id) == Some(&(file_len, mtime_ms)) {
                    continue;
                }
                out.push((session, path, file_len, mtime_ms));
            }
            out
        })
        .await
        .unwrap_or_default();

    let mut total_indexed = 0usize;
    for chunk in pending.chunks(INDEX_BATCH_SIZE) {
        let batch: Vec<(SessionRecord, std::path::PathBuf, i64, i64)> = chunk.to_vec();
        let scanned = tokio::task::spawn_blocking(move || {
            batch
                .into_iter()
                .map(|(session, path, file_len, mtime_ms)| {
                    let extracted =
                        scan_transcript_file(session.harness, &session.id, &session.cwd, &path);
                    let repos_with_git: Vec<(String, Option<String>, Option<String>)> = extracted
                        .repo_roots
                        .into_iter()
                        .map(|root| {
                            let (slug, branch) = workspace::repo_git_identity(Path::new(&root));
                            (root, slug, branch)
                        })
                        .collect();
                    ScannedSession {
                        session_id: session.id,
                        file_len,
                        mtime_ms,
                        repos: repos_with_git,
                        pr_links: extracted.pr_links,
                    }
                })
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();

        let mut found_signals = false;
        for item in scanned {
            total_indexed += 1;
            if !item.repos.is_empty() || !item.pr_links.is_empty() {
                found_signals = true;
            }
            for (repo_root, slug, branch) in item.repos {
                let _ = state.db.record_session_repo_with_git(
                    &item.session_id,
                    &repo_root,
                    slug.as_deref(),
                    branch.as_deref(),
                );
            }
            let _ = state
                .db
                .record_session_pr_links(&item.session_id, &item.pr_links);
            let _ = state
                .db
                .set_transcript_scan_cursor(&item.session_id, item.file_len, item.mtime_ms);
        }

        if found_signals {
            let (feed, has_feed) = state.prs.cached_open_feed();
            if has_feed && !feed.is_empty() {
                apply_feed_matches(state, &feed).await;
            }
        }
    }
    total_indexed
}

async fn backfill_session_repo_identities(state: &AppState) {
    let rows = state.db.list_all_session_repos().unwrap_or_default();
    let missing: Vec<(String, String)> = rows
        .into_iter()
        .filter(|r| r.repo_slug.is_none())
        .map(|r| (r.session_id, r.repo_root))
        .collect();
    if missing.is_empty() {
        return;
    }
    let unique_roots: Vec<String> = missing
        .iter()
        .map(|(_, root)| root.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let resolved: HashMap<String, (Option<String>, Option<String>)> =
        tokio::task::spawn_blocking(move || {
            unique_roots
                .into_iter()
                .map(|root| {
                    let identity = workspace::repo_git_identity(Path::new(&root));
                    (root, identity)
                })
                .collect()
        })
        .await
        .unwrap_or_default();
    for (sid, root) in missing {
        if let Some((slug, branch)) = resolved.get(&root)
            && (slug.is_some() || branch.is_some())
        {
            let _ = state
                .db
                .update_session_repo_git(&sid, &root, slug.as_deref(), branch.as_deref());
        }
    }
}

struct ScannedSession {
    session_id: String,
    file_len: i64,
    mtime_ms: i64,
    repos: Vec<(String, Option<String>, Option<String>)>,
    pr_links: Vec<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct TranscriptScanOutput {
    repo_roots: Vec<String>,
    pr_links: Vec<String>,
}

pub(crate) fn file_cursor(path: &Path) -> Option<(i64, i64)> {
    let meta = std::fs::metadata(path).ok()?;
    let len = i64::try_from(meta.len()).unwrap_or(i64::MAX);
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    Some((len, mtime))
}

fn line_may_have_file_tool(harness: eliv_core::HarnessKind, line: &str) -> bool {
    if harness == eliv_core::HarnessKind::Claude && !line.contains("\"assistant\"") {
        return false;
    }
    if harness == eliv_core::HarnessKind::Codex && line.contains("apply_patch") {
        return true;
    }
    let has_tool_call = line.contains("\"tool_use\"")
        || line.contains("\"toolCall\"")
        || line.contains("\"tool_calls\"")
        || line.contains("\"function_call\"")
        || line.contains("\"custom_tool_call\"");
    if !has_tool_call {
        return false;
    }
    let has_path_key = line.contains("\"file_path\"")
        || line.contains("\"path\"")
        || line.contains("\"target_file\"")
        || line.contains("\"TargetFile\"");
    if !has_path_key {
        return false;
    }
    // Fast prefilter before serde_json: skips Read/Glob/Grep/Bash tool calls while accepting every tool in
    // `preview::is_mutating_file_tool` regardless of casing.
    line.contains("Write")
        || line.contains("write")
        || line.contains("Edit")
        || line.contains("edit")
        || line.contains("replace_file")
        || line.contains("patch")
        || line.contains("Patch")
        || line.contains("create_file")
        || line.contains("str_replace")
}

/// Streams a transcript file line-by-line (reusing a single buffer, skipping JSON parsing on non-matching lines) to
/// extract mutating-tool git repo roots and GitHub PR URLs.
fn scan_transcript_file(
    harness: eliv_core::HarnessKind,
    session_id: &str,
    cwd: &str,
    path: &Path,
) -> TranscriptScanOutput {
    let Ok(file) = File::open(path) else {
        return TranscriptScanOutput::default();
    };
    let mut reader = BufReader::with_capacity(128 * 1024, file);
    let provider = eliv_providers::provider_for(harness);

    let mut repo_roots: Vec<String> = Vec::new();
    let mut seen_repos: HashSet<String> = HashSet::new();
    let mut pr_links: Vec<String> = Vec::new();
    let mut seen_links: HashSet<String> = HashSet::new();
    let mut line = String::new();

    loop {
        line.clear();
        let Ok(read) = reader.read_line(&mut line) else {
            break;
        };
        if read == 0 {
            break;
        }
        let has_pr_hint = line.contains("github.com/") && line.contains("/pull/");
        let has_tool_hint = line_may_have_file_tool(harness, &line);
        if !has_pr_hint && !has_tool_hint {
            continue;
        }
        let doc = provider.parse_transcript_lines(session_id, None, std::slice::from_ref(&line));
        for item in &doc.items {
            let is_prose_role = matches!(
                item.role,
                eliv_core::transcript::TranscriptRole::User
                    | eliv_core::transcript::TranscriptRole::Assistant
            );
            for block in &item.blocks {
                match block {
                    eliv_core::TranscriptBlock::Text { text } if has_pr_hint && is_prose_role => {
                        for link in github::pr_links(text) {
                            if seen_links.insert(link.clone()) {
                                pr_links.push(link);
                            }
                        }
                    }
                    eliv_core::TranscriptBlock::ToolCall { name, args, .. } if has_tool_hint => {
                        if !crate::preview::is_mutating_file_tool(Some(name)) {
                            continue;
                        }
                        let raw_path = args
                            .get("file_path")
                            .or_else(|| args.get("path"))
                            .or_else(|| args.get("target_file"))
                            .or_else(|| args.get("TargetFile"))
                            .and_then(|v| v.as_str());
                        let patch = (name == "apply_patch")
                            .then(|| {
                                args.get("input")
                                    .or_else(|| args.get("patch"))
                                    .and_then(|v| v.as_str())
                            })
                            .flatten();
                        for raw in raw_path
                            .into_iter()
                            .chain(patch.into_iter().flat_map(eliv_providers::codex::patch_paths))
                        {
                            let resolved = crate::routes::resolve_session_file(cwd, raw);
                            if let Some(repo) =
                                eliv_core::git::find_git_root_fast(Path::new(&resolved))
                            {
                                let key = eliv_core::git::path_norm_key(&repo);
                                if seen_repos.insert(key) {
                                    repo_roots.push(repo);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    TranscriptScanOutput {
        repo_roots,
        pr_links,
    }
}

/// Scans one session's transcript if its `(len, mtime)` changed and persists newly discovered repos and PR links.
async fn sync_single_session_transcript(state: &AppState, session: &SessionRecord) {
    let profile = state.profile_config(&session.profile_name);
    let cursors = state.db.list_transcript_scan_cursors().unwrap_or_default();
    let existing_cursor = cursors.get(&session.id).copied();
    let sess = session.clone();

    let scanned = tokio::task::spawn_blocking(move || {
        let path = eliv_providers::resolve_transcript_path(&sess, profile.as_ref())?;
        let (file_len, mtime_ms) = file_cursor(&path)?;
        if existing_cursor == Some((file_len, mtime_ms)) {
            return None;
        }
        let extracted = scan_transcript_file(sess.harness, &sess.id, &sess.cwd, &path);
        let repos: Vec<(String, Option<String>, Option<String>)> = extracted
            .repo_roots
            .into_iter()
            .map(|root| {
                let (slug, branch) = workspace::repo_git_identity(Path::new(&root));
                (root, slug, branch)
            })
            .collect();
        Some(ScannedSession {
            session_id: sess.id,
            file_len,
            mtime_ms,
            repos,
            pr_links: extracted.pr_links,
        })
    })
    .await
    .ok()
    .flatten();

    if let Some(item) = scanned {
        for (repo_root, slug, branch) in item.repos {
            let _ = state.db.record_session_repo_with_git(
                &item.session_id,
                &repo_root,
                slug.as_deref(),
                branch.as_deref(),
            );
        }
        let _ = state
            .db
            .record_session_pr_links(&item.session_id, &item.pr_links);
        let _ = state
            .db
            .set_transcript_scan_cursor(&item.session_id, item.file_len, item.mtime_ms);
    }
}

async fn gh_ready(state: &AppState) -> bool {
    let cached = *state.prs.gh.lock().expect("pr cache mutex poisoned");
    if let Some((at, status)) = cached
        && at.elapsed() < GH_STATUS_TTL
    {
        return status == GhStatus::Ready;
    }
    let status = tokio::task::spawn_blocking(github::gh_status)
        .await
        .unwrap_or(GhStatus::NotFound);
    *state.prs.gh.lock().expect("pr cache mutex poisoned") = Some((Instant::now(), status));
    status == GhStatus::Ready
}

enum Lookup {
    Branch { slug: String, branch: String },
    Link(String),
}

async fn refresh_session(state: &Arc<AppState>, session_id: &str) {
    let Ok(Some(session)) = state.db.get_session(session_id) else {
        return;
    };
    sync_single_session_transcript(state, &session).await;

    if !gh_ready(state).await {
        return;
    }

    let mut repos = state.db.list_session_repos(session_id).unwrap_or_default();
    if state.layout_of(&session.project_id) == WorkspaceLayout::Single
        && let Some(cwd_repo) = eliv_core::git::find_git_root_fast(Path::new(&session.cwd))
    {
        repos.insert(0, cwd_repo);
    }

    let mut lookups: Vec<Lookup> = Vec::new();
    let mut own: HashSet<(String, String)> = HashSet::new();

    for b in workspace::session_own_branches(&repos) {
        if let Some(url) = workspace::origin_url_fast(Path::new(&b.repo_root))
            && let Some(slug) = github::github_slug(&url)
        {
            let key = (slug.to_ascii_lowercase(), b.branch.clone());
            if own.insert(key) {
                lookups.push(Lookup::Branch {
                    slug,
                    branch: b.branch,
                });
            }
        }
    }

    // Also consult persisted `(repo_slug, branch)` rows so deleted worktrees keep their branch lookups.
    if let Ok(all_repos) = state.db.list_all_session_repos() {
        for rec in all_repos.into_iter().filter(|r| r.session_id == session_id) {
            if own.len() >= workspace::MAX_SESSION_REPOS {
                break;
            }
            if let (Some(slug), Some(branch)) = (rec.repo_slug, rec.branch)
                && !is_default_branch_name(&branch)
                && own.insert((slug.to_ascii_lowercase(), branch.clone()))
            {
                lookups.push(Lookup::Branch { slug, branch });
            }
        }
    }

    let index = project_repo_index(state).await;
    let mut project_slugs: HashSet<String> = index
        .projects_of
        .iter()
        .filter(|(_, pids)| pids.iter().any(|pid| pid == &session.project_id))
        .map(|(slug, _)| slug.clone())
        .collect();
    for (slug, _) in &own {
        project_slugs.insert(slug.clone());
    }

    let links = state.db.list_session_pr_links(session_id).unwrap_or_default();
    lookups.extend(
        links
            .into_iter()
            .rev()
            .filter(|url| {
                project_slugs.is_empty()
                    || pr_url_repo_slug(url).is_some_and(|slug| project_slugs.contains(&slug))
            })
            .take(MAX_LINKS)
            .map(Lookup::Link),
    );

    let found = join_all(lookups.into_iter().map(|lookup| async move {
        let _slot = state.prs.gh_slots.acquire().await.ok()?;
        tokio::task::spawn_blocking(move || match lookup {
            Lookup::Branch { slug, branch } => {
                github::prs_for_branch(&slug, &branch).unwrap_or_default()
            }
            Lookup::Link(url) => github::pr_by_url(&url).into_iter().collect(),
        })
        .await
        .ok()
    }))
    .await;

    let open_urls = state.prs.open_feed_urls();
    let mut prs: Vec<PullRequest> = Vec::new();
    for mut pr in found.into_iter().flatten().flatten() {
        let is_own_branch = own.contains(&(pr.repo.to_ascii_lowercase(), pr.head_branch.clone()));
        let in_open_feed = open_urls.contains(&pr.url);
        if is_own_branch || in_open_feed {
            pr.own = true;
        }
        if !should_keep_fetched_pr(&pr, is_own_branch, in_open_feed, session.created_at) {
            continue;
        }
        if let Some(existing) = prs.iter_mut().find(|known| known.url == pr.url) {
            existing.own |= pr.own;
        } else {
            prs.push(pr);
        }
    }
    sort_and_cap_prs(&mut prs);
    if state.prs.store_fetched(session_id, prs) {
        state.reprobe_if_pr_bases_changed(session_id);
        state.broadcast(ServerEvent::SessionUpsert {
            session: state.session_view(session),
        });
    }
}

fn is_active_pr(pr: &PullRequest) -> bool {
    matches!(pr.state.as_str(), "open" | "draft")
}

/// Extracts lowercase `owner/repo` from a GitHub pull request URL.
fn pr_url_repo_slug(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://github.com/")?;
    let mut parts = rest.split('/');
    let (owner, repo, kind) = (parts.next()?, parts.next()?, parts.next()?);
    if owner.is_empty() || repo.is_empty() || kind != "pull" {
        return None;
    }
    Some(format!("{owner}/{repo}").to_ascii_lowercase())
}

/// Parses GitHub UTC timestamps (`YYYY-MM-DDTHH:MM:SSZ`, optional fractional seconds) into epoch milliseconds.
pub(crate) fn parse_iso_utc_ms(ts: &str) -> Option<i64> {
    let s = ts.trim().strip_suffix('Z')?;
    let (date, time_full) = s.split_once('T')?;
    let time = time_full.split('.').next()?;
    let mut dp = date.split('-');
    let year: i64 = dp.next()?.parse().ok()?;
    let month: u32 = dp.next()?.parse().ok()?;
    let day: u32 = dp.next()?.parse().ok()?;
    let mut tp = time.split(':');
    let hour: i64 = tp.next()?.parse().ok()?;
    let min: i64 = tp.next()?.parse().ok()?;
    let sec: i64 = tp.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || min > 59 || sec > 59 {
        return None;
    }
    // Howard Hinnant's civil-to-days algorithm (days since 1970-01-01).
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u32;
    let m_adj = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * m_adj + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + i64::from(doe) - 719_468;
    Some((days * 86_400 + hour * 3600 + min * 60 + sec) * 1000)
}

/// Filters out old merged/closed PRs casually mentioned in text that predated the session, while keeping every PR
/// owned by the session's branches, every open/draft PR, and any PR merged/updated during the session.
fn should_keep_fetched_pr(
    pr: &PullRequest,
    is_own_branch: bool,
    in_open_feed: bool,
    session_created_at: i64,
) -> bool {
    if is_own_branch || in_open_feed || is_active_pr(pr) {
        return true;
    }
    parse_iso_utc_ms(&pr.updated_at).is_some_and(|ms| ms >= session_created_at)
}

fn is_default_branch_name(branch: &str) -> bool {
    matches!(branch.trim().to_ascii_lowercase().as_str(), "main" | "master")
}

fn sort_and_cap_prs(prs: &mut Vec<PullRequest>) {
    prs.sort_by(|a, b| {
        b.own
            .cmp(&a.own)
            .then_with(|| is_active_pr(b).cmp(&is_active_pr(a)))
            .then_with(|| b.updated_at.cmp(&a.updated_at))
    });
    prs.truncate(MAX_PRS);
}

/// Combines fresh GraphQL open-PR matches with per-session fetched PRs (which may hold merged/closed PRs or
/// referenced PRs by other authors). Same URL keeps fresh open data unless per-session fetch observed merged/closed.
pub(crate) fn merge_session_prs(
    matched: Vec<PullRequest>,
    fetched: Vec<PullRequest>,
) -> Vec<PullRequest> {
    if matched.is_empty() && fetched.is_empty() {
        return Vec::new();
    }
    let mut by_url: HashMap<String, PullRequest> = HashMap::new();
    for pr in fetched {
        by_url.insert(pr.url.clone(), pr);
    }
    for mut pr in matched {
        pr.own = true;
        match by_url.get(&pr.url) {
            Some(existing) if !is_active_pr(existing) && existing.updated_at > pr.updated_at => {
                // Keep newer merged/closed state from an explicit per-session refresh.
            }
            _ => {
                by_url.insert(pr.url.clone(), pr);
            }
        }
    }
    let mut out: Vec<PullRequest> = by_url.into_values().collect();
    sort_and_cap_prs(&mut out);
    out
}

/// Matches the GraphQL open-PR feed against all known sessions using persisted `(repo_slug, branch)` records (Tier 1)
/// and transcript PR URL links as fallback when no session owns the PR's branch (Tier 2).
pub(crate) fn match_open_prs_to_sessions(
    open_prs: &[PullRequest],
    projects_of: &HashMap<String, Vec<String>>,
    project_root_slugs: &HashMap<String, String>,
    project_layouts: &HashMap<String, WorkspaceLayout>,
    sessions: &[SessionRecord],
    session_repos: &[SessionRepoRecord],
    session_pr_links: &[(String, String)],
) -> HashMap<String, Vec<PullRequest>> {
    let session_project: HashMap<&str, &str> = sessions
        .iter()
        .map(|s| (s.id.as_str(), s.project_id.as_str()))
        .collect();

    let mut branch_owners: HashMap<(String, String), Vec<String>> = HashMap::new();
    let mut add_branch = |slug_lower: String, branch: String, session_id: &str| {
        if branch.is_empty() || is_default_branch_name(&branch) {
            return;
        }
        let list = branch_owners.entry((slug_lower, branch)).or_default();
        if !list.iter().any(|id| id == session_id) {
            list.push(session_id.to_string());
        }
    };

    for rec in session_repos {
        if let (Some(slug), Some(branch)) = (rec.repo_slug.as_deref(), rec.branch.as_deref()) {
            add_branch(slug.to_ascii_lowercase(), branch.to_string(), &rec.session_id);
        }
    }
    for session in sessions {
        if project_layouts.get(&session.project_id).copied() == Some(WorkspaceLayout::Single)
            && let (Some(slug), Some(branch)) = (
                project_root_slugs.get(&session.project_id),
                session.git_branch.as_deref(),
            )
        {
            add_branch(slug.clone(), branch.to_string(), &session.id);
        }
    }

    let mut link_owners: HashMap<&str, Vec<&str>> = HashMap::new();
    for (sid, url) in session_pr_links {
        let list = link_owners.entry(url.as_str()).or_default();
        if !list.contains(&sid.as_str()) {
            list.push(sid.as_str());
        }
    }

    let mut out: HashMap<String, Vec<PullRequest>> = HashMap::new();
    for pr in open_prs {
        let repo_key = pr.repo.to_ascii_lowercase();
        let Some(valid_projects) = projects_of.get(&repo_key) else {
            continue;
        };
        let in_valid_project = |sid: &str| {
            session_project
                .get(sid)
                .is_some_and(|pid| valid_projects.iter().any(|p| p == pid))
        };

        let mut matched_sids: Vec<String> = Vec::new();
        if !pr.head_branch.is_empty()
            && !is_default_branch_name(&pr.head_branch)
            && let Some(owners) = branch_owners.get(&(repo_key.clone(), pr.head_branch.clone()))
        {
            matched_sids.extend(
                owners
                    .iter()
                    .filter(|sid| in_valid_project(sid))
                    .cloned(),
            );
        }

        if matched_sids.is_empty()
            && let Some(owners) = link_owners.get(pr.url.as_str())
        {
            matched_sids.extend(
                owners
                    .iter()
                    .copied()
                    .filter(|sid| in_valid_project(sid))
                    .map(str::to_string),
            );
        }

        for sid in matched_sids {
            let entry = out.entry(sid).or_default();
            if !entry.iter().any(|known| known.url == pr.url) {
                let mut owned = pr.clone();
                owned.own = true;
                entry.push(owned);
            }
        }
    }

    for prs in out.values_mut() {
        sort_and_cap_prs(prs);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use eliv_core::types::{HarnessKind, SessionKind, SessionStatus, TitleSource};
    use std::process::Command;

    fn sample_session(
        id: &str,
        project_id: &str,
        status: SessionStatus,
        git_branch: Option<&str>,
    ) -> SessionRecord {
        SessionRecord {
            id: id.to_string(),
            project_id: project_id.to_string(),
            profile_name: "claude".to_string(),
            harness: HarnessKind::Claude,
            kind: SessionKind::Interactive,
            parent_session_id: None,
            title: id.to_string(),
            title_source: TitleSource::Auto,
            status,
            cwd: "/tmp/p".to_string(),
            git_branch: git_branch.map(str::to_string),
            git_dirty_files: None,
            git_insertions: None,
            git_deletions: None,
            native_session_id: None,
            transcript_path: None,
            exit_code: None,
            error_message: None,
            created_at: 100,
            updated_at: 100,
            last_activity_at: 100,
            settled_at: None,
        }
    }

    fn sample_pr(repo: &str, number: i64, branch: &str, state: &str, own: bool) -> PullRequest {
        PullRequest {
            repo: repo.to_string(),
            number,
            title: format!("PR {number}"),
            url: format!("https://github.com/{repo}/pull/{number}"),
            state: state.to_string(),
            checks: "passing".to_string(),
            review: None,
            head_branch: branch.to_string(),
            base_branch: Some("staging".to_string()),
            updated_at: format!("2026-05-10T10:{number:02}:00Z"),
            own,
        }
    }

    #[test]
    fn matches_open_prs_by_own_branch_before_transcript_links_and_skips_defaults() {
        let projects_of = HashMap::from([
            ("cedar/engine".to_string(), vec!["p-wrap".to_string()]),
            ("cedar/cli".to_string(), vec!["p-wrap".to_string()]),
            ("cedar/solo".to_string(), vec!["p-single".to_string()]),
        ]);
        let root_slugs = HashMap::from([("p-single".to_string(), "cedar/solo".to_string())]);
        let layouts = HashMap::from([
            ("p-wrap".to_string(), WorkspaceLayout::Wrapper),
            ("p-single".to_string(), WorkspaceLayout::Single),
        ]);
        let sessions = vec![
            sample_session("s-engine", "p-wrap", SessionStatus::Settled, None),
            sample_session("s-bystander", "p-wrap", SessionStatus::Idle, None),
            sample_session("s-bash-only", "p-wrap", SessionStatus::Idle, None),
            sample_session("s-single", "p-single", SessionStatus::Idle, Some("feat/ui")),
            sample_session("s-main", "p-single", SessionStatus::Idle, Some("main")),
        ];
        let repos = vec![SessionRepoRecord {
            session_id: "s-engine".to_string(),
            repo_root: "/tmp/ws/worktrees/billing/engine".to_string(),
            repo_slug: Some("cedar/engine".to_string()),
            branch: Some("dev/billing".to_string()),
            last_seen_at: 10,
        }];
        let links = vec![
            // Bystander merely mentioned PR #18 (owned by s-engine's branch): must not claim it.
            ("s-bystander".to_string(), "https://github.com/cedar/engine/pull/18".to_string()),
            // Bash-only session printed PR #24 (no branch owner): Tier 2 fallback claims it.
            ("s-bash-only".to_string(), "https://github.com/cedar/cli/pull/24".to_string()),
        ];

        let open_prs = vec![
            sample_pr("cedar/engine", 18, "dev/billing", "open", true),
            sample_pr("cedar/cli", 24, "dev/billing", "open", true),
            sample_pr("cedar/solo", 31, "feat/ui", "draft", true),
            sample_pr("cedar/solo", 32, "main", "open", true),
            sample_pr("cedar/other", 35, "dev/export", "open", true),
        ];

        let matched = match_open_prs_to_sessions(
            &open_prs,
            &projects_of,
            &root_slugs,
            &layouts,
            &sessions,
            &repos,
            &links,
        );

        assert_eq!(matched.get("s-engine").map(|v| v[0].number), Some(18));
        assert!(!matched.contains_key("s-bystander"));
        assert_eq!(matched.get("s-bash-only").map(|v| v[0].number), Some(24));
        assert_eq!(matched.get("s-single").map(|v| v[0].number), Some(31));
        assert!(!matched.contains_key("s-main"));
    }

    #[test]
    fn merges_matched_and_fetched_prs_with_own_open_first_and_preserves_merged() {
        let mut fresh_open = sample_pr("cedar/engine", 18, "dev/billing", "open", true);
        fresh_open.checks = "failing".to_string();

        let stale_open = sample_pr("cedar/engine", 18, "dev/billing", "open", true);
        let merged_own = sample_pr("cedar/engine", 5, "dev/legacy", "merged", true);
        let other_open = sample_pr("cedar/engine", 99, "teammate/fix", "open", false);

        let merged = merge_session_prs(vec![fresh_open], vec![stale_open, merged_own, other_open]);
        assert_eq!(merged.len(), 3);
        assert_eq!((merged[0].number, merged[0].checks.as_str(), merged[0].own), (18, "failing", true));
        assert_eq!((merged[1].number, merged[1].state.as_str(), merged[1].own), (5, "merged", true));
        assert_eq!((merged[2].number, merged[2].own), (99, false));
    }

    #[test]
    fn streams_transcript_for_mutating_repos_and_pr_links() {
        let dir = std::env::temp_dir().join(format!("eliv-scan-{}", ulid::Ulid::new()));
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let out = Command::new("git")
            .args(["init", "-q", "-b", "main"])
            .current_dir(&repo)
            .output()
            .unwrap();
        assert!(out.status.success());

        let edited = repo.join("src.ts");
        std::fs::write(&edited, "export const x = 1;\n").unwrap();
        let read_only = dir.join("other-repo");
        std::fs::create_dir_all(&read_only).unwrap();
        let _ = Command::new("git")
            .args(["init", "-q", "-b", "main"])
            .current_dir(&read_only)
            .output();
        let read_file = read_only.join("readme.md");
        std::fs::write(&read_file, "hi").unwrap();

        let transcript = dir.join("session.jsonl");
        let lines = [
            serde_json::json!({
                "type": "assistant",
                "message": {
                    "role": "assistant",
                    "content": [
                        {"type": "tool_use", "id": "t1", "name": "Read", "input": {"file_path": read_file.to_string_lossy()}},
                        {"type": "tool_use", "id": "t2", "name": "Edit", "input": {"file_path": edited.to_string_lossy()}}
                    ]
                }
            })
            .to_string(),
            serde_json::json!({
                "type": "user",
                "message": {
                    "role": "user",
                    "content": [
                        {"type": "tool_result", "tool_use_id": "t1", "content": "list output: https://github.com/cedar/service/pull/104 https://github.com/cedar/service/pull/108"}
                    ]
                }
            })
            .to_string(),
            serde_json::json!({
                "type": "user",
                "message": {
                    "role": "user",
                    "content": "Please check https://github.com/cedar/service/pull/211 too"
                }
            })
            .to_string(),
            serde_json::json!({
                "type": "assistant",
                "message": {
                    "role": "assistant",
                    "content": [
                        {"type": "thinking", "thinking": "Comparing with https://github.com/cedar/service/pull/19"},
                        {"type": "text", "text": "Opened https://github.com/cedar/service/pull/215"}
                    ]
                }
            })
            .to_string(),
        ];
        std::fs::write(&transcript, lines.join("\n")).unwrap();

        let result = scan_transcript_file(
            HarnessKind::Claude,
            "s1",
            dir.to_str().unwrap(),
            &transcript,
        );
        assert_eq!(result.repo_roots.len(), 1);
        assert!(result.repo_roots[0].ends_with("repo"));
        assert_eq!(
            result.pr_links,
            vec![
                "https://github.com/cedar/service/pull/211",
                "https://github.com/cedar/service/pull/215",
            ]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scans_codex_rollout_for_apply_patch_repos_and_pr_links() {
        let dir = std::env::temp_dir().join(format!("eliv-pulls-codex-{}", ulid::Ulid::new()));
        let repo = dir.join("repos").join("app");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(repo.join("src")).unwrap();
        let file = repo.join("src").join("lib.rs");
        std::fs::write(&file, "pub fn hi() {}\n").unwrap();

        let transcript = dir.join("rollout.jsonl");
        let lines = [
            serde_json::json!({
                "type": "response_item",
                "payload": {
                    "type": "custom_tool_call",
                    "call_id": "c1",
                    "name": "apply_patch",
                    "input": "*** Begin Patch\n*** Update File: repos/app/src/lib.rs\n@@\n-pub fn hi() {}\n+pub fn hi() -> i32 { 1 }\n*** End Patch"
                }
            })
            .to_string(),
            serde_json::json!({
                "type": "response_item",
                "payload": {
                    "type": "message",
                    "role": "assistant",
                    "content": [{"type": "output_text", "text": "Opened https://github.com/cedar/service/pull/31"}]
                }
            })
            .to_string(),
        ];
        std::fs::write(&transcript, lines.join("\n")).unwrap();

        let result = scan_transcript_file(
            HarnessKind::Codex,
            "s-codex",
            dir.to_str().unwrap(),
            &transcript,
        );
        assert_eq!(result.repo_roots.len(), 1);
        assert!(result.repo_roots[0].ends_with("app"));
        assert_eq!(
            result.pr_links,
            vec!["https://github.com/cedar/service/pull/31"]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn filters_pre_session_merged_links_and_extracts_repo_slugs() {
        assert_eq!(
            pr_url_repo_slug("https://github.com/northwind/ledger-api/pull/418").as_deref(),
            Some("northwind/ledger-api")
        );
        assert_eq!(pr_url_repo_slug("https://github.com/cedar/service/issues/1"), None);

        let session_start = parse_iso_utc_ms("2026-05-10T09:00:00Z").unwrap();
        let mut old_merged = sample_pr("northwind/ledger-api", 104, "old-feat", "merged", false);
        old_merged.updated_at = "2026-04-01T12:00:00Z".to_string();
        assert!(!should_keep_fetched_pr(&old_merged, false, false, session_start));
        // Own branch merged PRs stay visible even if older.
        assert!(should_keep_fetched_pr(&old_merged, true, false, session_start));

        let mut session_merged = sample_pr("northwind/ledger-api", 418, "fix-retry", "merged", false);
        session_merged.updated_at = "2026-05-10T09:35:00Z".to_string();
        assert!(should_keep_fetched_pr(&session_merged, false, false, session_start));

        let mut old_open = sample_pr("northwind/ledger-api", 84, "teammate/pr", "open", false);
        old_open.updated_at = "2026-04-01T12:00:00Z".to_string();
        assert!(should_keep_fetched_pr(&old_open, false, false, session_start));
    }
}
