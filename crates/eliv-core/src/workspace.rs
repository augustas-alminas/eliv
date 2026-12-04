//! Workspace layout and change attribution: a single repo, or a wrapper repo with other repos nested inside it.
//! The rules are in `docs/workspaces.md`.

use crate::config::normalize_path;
use crate::git::{self, DiffMode, GitChangesReport, path_norm_key};
use crate::git_refs::git_dirs;
use crate::types::SessionWork;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::DirEntry;
use std::path::{Path, PathBuf};

/// A session's changes are probed in at most this many of its repos.
pub const MAX_SESSION_REPOS: usize = 6;

/// Directory entries examined at most while detecting a layout, so detection stays cheap on any repo.
const MAX_LAYOUT_ENTRIES: usize = 2_000;

/// Folders never searched for nested repos: dependencies and build output. Dot-folders are skipped too.
const SKIPPED_DIRS: [&str; 3] = ["node_modules", "target", "dist"];
/// Repos inside a wrapper whose GitHub remotes are searched for open pull requests.
const MAX_PROJECT_REPOS: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceLayout {
    #[default]
    Single,
    Wrapper,
}

impl WorkspaceLayout {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "single" => Some(Self::Single),
            "wrapper" => Some(Self::Wrapper),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Wrapper => "wrapper",
        }
    }
}

/// How a wrapper repo's changes belong to a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoScope {
    /// A checkout on a branch of its own (a task worktree): all its changes are the task's.
    Own,
    /// A checkout on its default branch or detached (the wrapper root, main clones, or a shared docs checkout): only
    /// the files the session wrote are its.
    Shared,
}

impl RepoScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Own => "own",
            Self::Shared => "shared",
        }
    }
}

/// A wrapper holds other git repos (not submodules) among its children or grandchildren. A bounded, stat-only walk
/// that skips dot-folders, dependencies, build output and links.
pub fn detect_layout(root: &Path) -> WorkspaceLayout {
    let submodules = submodule_paths(root);
    let mut budget = MAX_LAYOUT_ENTRIES;
    let mut level: Vec<PathBuf> = vec![root.to_path_buf()];
    for _depth in 0..2 {
        let mut next = Vec::new();
        for dir in level {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                if budget == 0 {
                    return WorkspaceLayout::Single;
                }
                budget -= 1;
                if !is_searchable_dir(&entry) {
                    continue;
                }
                let path = entry.path();
                if path.join(".git").exists() && !is_submodule(&path, root, &submodules) {
                    return WorkspaceLayout::Wrapper;
                }
                next.push(path);
            }
        }
        level = next;
    }
    WorkspaceLayout::Single
}

/// The repos inside a project folder within two levels (submodules and the folders detection skips left out, and no
/// descent into a repo), at most `max`, with the same entry budget as `detect_layout`. The root itself is not included.
pub fn nested_repos(root: &Path, max: usize) -> Vec<PathBuf> {
    let submodules = submodule_paths(root);
    let mut budget = MAX_LAYOUT_ENTRIES;
    let mut found = Vec::new();
    let mut level: Vec<PathBuf> = vec![root.to_path_buf()];
    for _depth in 0..2 {
        let mut next = Vec::new();
        for dir in level {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                if budget == 0 || found.len() >= max {
                    return found;
                }
                budget -= 1;
                if !is_searchable_dir(&entry) {
                    continue;
                }
                let path = entry.path();
                if path.join(".git").exists() {
                    if !is_submodule(&path, root, &submodules) {
                        found.push(path);
                    }
                } else {
                    next.push(path);
                }
            }
        }
        level = next;
    }
    found
}

/// The GitHub repos (`owner/name`) of a project: its root repo, plus in a wrapper the repos inside it, from each
/// `origin` URL (file reads only), without repeats.
pub fn project_github_slugs(root: &Path, layout: WorkspaceLayout) -> Vec<String> {
    let mut repos = vec![root.to_path_buf()];
    if layout == WorkspaceLayout::Wrapper {
        repos.extend(nested_repos(root, MAX_PROJECT_REPOS));
    }
    let mut slugs: Vec<String> = Vec::new();
    for repo in repos {
        let Some(slug) = origin_url_fast(&repo).and_then(|url| crate::github::github_slug(&url)) else {
            continue;
        };
        if !slugs.iter().any(|known| known.eq_ignore_ascii_case(&slug)) {
            slugs.push(slug);
        }
    }
    slugs
}

fn is_searchable_dir(entry: &DirEntry) -> bool {
    let is_dir = entry
        .file_type()
        .is_ok_and(|t| t.is_dir() && !t.is_symlink());
    let name = entry.file_name();
    let name = name.to_string_lossy();
    is_dir && !name.starts_with('.') && !SKIPPED_DIRS.contains(&name.as_ref())
}

fn submodule_paths(root: &Path) -> HashSet<String> {
    let Ok(text) = std::fs::read_to_string(root.join(".gitmodules")) else {
        return HashSet::new();
    };
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("path"))
        .filter_map(|rest| rest.trim_start().strip_prefix('='))
        .map(|rel| path_norm_key(&normalize_path(&root.join(rel.trim()))))
        .collect()
}

fn is_submodule(path: &Path, _root: &Path, submodules: &HashSet<String>) -> bool {
    submodules.contains(&path_norm_key(&normalize_path(path)))
}

/// The checked-out branch, read from `HEAD` without a process; `None` when detached.
pub fn current_branch_fast(repo_root: &Path) -> Option<String> {
    let (git_dir, _) = git_dirs(repo_root)?;
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    head.trim()
        .strip_prefix("ref: refs/heads/")
        .map(str::to_string)
}

/// The remote's default branch (`origin/HEAD`'s target), read without a process.
pub fn default_branch_fast(repo_root: &Path) -> Option<String> {
    let (_, common) = git_dirs(repo_root)?;
    let head = std::fs::read_to_string(common.join("refs/remotes/origin/HEAD")).ok()?;
    head.trim()
        .strip_prefix("ref: refs/remotes/origin/")
        .map(str::to_string)
}

/// The `origin` remote's URL from a checkout's git config, read without a process.
pub fn origin_url_fast(repo_root: &Path) -> Option<String> {
    let (_, common) = git_dirs(repo_root)?;
    let config = std::fs::read_to_string(common.join("config")).ok()?;
    let mut in_origin = false;
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            in_origin = line.replace(' ', "") == "[remote\"origin\"]";
        } else if in_origin
            && let Some(value) = line.strip_prefix("url").map(str::trim_start).and_then(|v| v.strip_prefix('='))
        {
            return Some(value.trim().to_string());
        }
    }
    None
}

/// The GitHub `owner/name` slug and checked-out branch of a repo root, read without a process. The branch is only
/// returned when the checkout is on a branch of its own (not its default branch, not detached), so persisted records
/// never match unrelated sessions on `main`/`master`.
pub fn repo_git_identity(repo_root: &Path) -> (Option<String>, Option<String>) {
    let slug = origin_url_fast(repo_root).and_then(|url| crate::github::github_slug(&url));
    let branch = current_branch_fast(repo_root).filter(|b| {
        repo_scope(Some(b.as_str()), default_branch_fast(repo_root).as_deref()) == RepoScope::Own
    });
    (slug, branch)
}

/// A checkout on a branch of its own, whose pull requests belong to the session that worked in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnBranch {
    pub repo_root: String,
    pub branch: String,
}

/// The branches a session's pull requests come from: each given repo checked out on a branch of its own (not its
/// default branch, not detached), most recent first, at most `MAX_SESSION_REPOS`.
pub fn session_own_branches(repos: &[String]) -> Vec<OwnBranch> {
    let mut seen = HashSet::new();
    repos
        .iter()
        .filter(|repo| seen.insert(path_norm_key(repo)))
        .filter_map(|repo| {
            let root = Path::new(repo.as_str());
            let branch = current_branch_fast(root)?;
            let scope = repo_scope(Some(&branch), default_branch_fast(root).as_deref());
            (scope == RepoScope::Own).then(|| OwnBranch {
                repo_root: repo.clone(),
                branch,
            })
        })
        .take(MAX_SESSION_REPOS)
        .collect()
}

/// In a wrapper, a checkout on a branch of its own is a task's; one on its default branch, or detached, is shared.
/// Without a known default branch, `main` and `master` count as default.
pub fn repo_scope(branch: Option<&str>, default_branch: Option<&str>) -> RepoScope {
    let Some(branch) = branch else {
        return RepoScope::Shared;
    };
    let is_default = match default_branch {
        Some(default) => branch == default,
        None => branch == "main" || branch == "master",
    };
    if is_default {
        RepoScope::Shared
    } else {
        RepoScope::Own
    }
}

/// Names a linked worktree's task by the folder holding it inside the project (`worktrees/<task>/<repo>` →
/// `<task>`). `None` for a main checkout, or a worktree directly in the project root or outside it.
pub fn worktree_task_label(repo_root: &Path, project_root: &Path) -> Option<String> {
    if !repo_root.join(".git").is_file() {
        return None;
    }
    let parent = repo_root.parent()?;
    let parent_key = path_norm_key(&normalize_path(parent));
    let project_key = path_norm_key(&normalize_path(project_root));
    if parent_key == project_key || !parent_key.starts_with(&format!("{project_key}/")) {
        return None;
    }
    parent.file_name().map(|n| n.to_string_lossy().into_owned())
}

/// The repos a session's changes are probed in: those it wrote in that still exist, most recent first, without
/// repeats, at most `MAX_SESSION_REPOS`.
pub fn session_repo_roots(repos: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    repos
        .iter()
        .filter(|repo| {
            let path = Path::new(repo.as_str());
            path.is_dir() && path.join(".git").exists() && seen.insert(path_norm_key(repo))
        })
        .take(MAX_SESSION_REPOS)
        .cloned()
        .collect()
}

/// A wrapper repo's scope, from its files (no process).
pub fn wrapper_repo_scope(repo_root: &Path) -> RepoScope {
    repo_scope(
        current_branch_fast(repo_root).as_deref(),
        default_branch_fast(repo_root).as_deref(),
    )
}

/// The mode a wrapper repo is probed in: an own repo in the one asked for, a shared checkout always against `HEAD`.
pub fn wrapper_probe_mode(scope: RepoScope, mode: DiffMode) -> DiffMode {
    match scope {
        RepoScope::Own => mode,
        RepoScope::Shared => DiffMode::Working,
    }
}

/// Every change in one repo of a wrapper, labelled with its task and scope (see `wrapper_probe_mode`).
/// Session-independent, so the sessions and surfaces sharing a repo share one probe; `session_view` narrows it.
pub fn probe_wrapper_repo(
    repo: &str,
    project_root: &Path,
    mode: DiffMode,
    bases: &[String],
    pr_base: Option<&str>,
) -> GitChangesReport {
    let root = Path::new(repo);
    let scope = wrapper_repo_scope(root);
    let label = git::format_repo_label(repo, Some(&normalize_path(project_root)));
    let mut report =
        git::probe_repo_changes(root, label, wrapper_probe_mode(scope, mode), bases, pr_base);
    report.task = worktree_task_label(root, project_root);
    report.scope = Some(scope.as_str().to_string());
    report
}

/// One session's view of a wrapper repo's probe: the files it wrote marked, a shared checkout narrowed to just those
/// (totals recounted). In `Working` mode an own task repo stays visible even when its working tree is clean so the
/// sidebar shows "Clean working tree." and the rail card keeps the task label; empty shared repos and empty Branch
/// views are dropped, and the starting folder is never a fallback.
pub fn session_view(
    report: &GitChangesReport,
    touched: &HashSet<String>,
    mode: DiffMode,
) -> Option<GitChangesReport> {
    let view = if report.scope.as_deref() == Some(RepoScope::Shared.as_str()) {
        let files: Vec<git::GitChangedFile> = report
            .files
            .iter()
            .filter(|file| touched.contains(&path_norm_key(&file.path)))
            .cloned()
            .map(|mut file| {
                file.touched_by_session = true;
                file
            })
            .collect();
        GitChangesReport {
            total_insertions: files.iter().filter_map(|f| f.insertions).sum(),
            total_deletions: files.iter().filter_map(|f| f.deletions).sum(),
            files,
            ..clone_without_files(report)
        }
    } else {
        let mut view = report.clone();
        git::mark_touched(&mut view, touched);
        view
    };
    let keep = !view.files.is_empty()
        || (mode == DiffMode::Working && view.scope.as_deref() == Some(RepoScope::Own.as_str()));
    keep.then_some(view)
}

fn clone_without_files(report: &GitChangesReport) -> GitChangesReport {
    GitChangesReport {
        repo_root: report.repo_root.clone(),
        label: report.label.clone(),
        branch: report.branch.clone(),
        mode: report.mode.clone(),
        base_ref: report.base_ref.clone(),
        files: Vec::new(),
        total_insertions: 0,
        total_deletions: 0,
        truncated: report.truncated,
        task: report.task.clone(),
        scope: report.scope.clone(),
    }
}

/// The one line the rail card shows for a wrapper session's own work, from its uncapped views (`session_view`) in the
/// session's chosen comparison mode: its latest task (or branch, or repo), how many others it touched, and the totals
/// (plus any files it wrote in shared repos). `None` when nothing is visible.
pub fn summarize_work(views: &[GitChangesReport], probed_at: i64) -> Option<SessionWork> {
    // Tasks name the work, most recent first; a shared checkout only names it when no task was touched.
    let mut tasks: Vec<String> = Vec::new();
    for report in views.iter().filter(|r| r.scope.as_deref() == Some("own")) {
        let label = report
            .task
            .clone()
            .or_else(|| report.branch.clone())
            .unwrap_or_else(|| report.label.clone());
        if !tasks.contains(&label) {
            tasks.push(label);
        }
    }
    let label = tasks
        .first()
        .cloned()
        .or_else(|| views.first().map(|r| r.label.clone()))?;
    Some(SessionWork {
        label,
        extra: i64::try_from(tasks.len().saturating_sub(1)).unwrap_or(0),
        files: views
            .iter()
            .map(|r| i64::try_from(r.files.len()).unwrap_or(0))
            .sum(),
        insertions: views.iter().map(|r| r.total_insertions).sum(),
        deletions: views.iter().map(|r| r.total_deletions).sum(),
        probed_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("eliv-ws-{name}-{}", ulid::Ulid::new()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn git(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// A session's views of its wrapper repos, as the daemon composes them.
    fn changes(repos: &[String], root: &Path, mode: DiffMode, touched: &HashSet<String>) -> Vec<GitChangesReport> {
        session_repo_roots(repos)
            .iter()
            .map(|repo| probe_wrapper_repo(repo, root, mode, &[], None))
            .filter_map(|report| session_view(&report, touched, mode))
            .collect()
    }

    fn work_line_in(
        repos: &[String],
        root: &Path,
        mode: DiffMode,
        touched: &HashSet<String>,
    ) -> Option<SessionWork> {
        summarize_work(&changes(repos, root, mode, touched), 7)
    }

    fn work_line(repos: &[String], root: &Path, touched: &HashSet<String>) -> Option<SessionWork> {
        work_line_in(repos, root, DiffMode::Branch, touched)
    }

    #[test]
    fn detects_a_wrapper_by_nested_repos_and_ignores_submodules_and_skipped_folders() {
        let single = temp("single");
        std::fs::create_dir_all(single.join(".git")).unwrap();
        std::fs::create_dir_all(single.join("node_modules/pkg/.git")).unwrap();
        std::fs::create_dir_all(single.join("vendor/lib/.git")).unwrap();
        std::fs::write(
            single.join(".gitmodules"),
            "[submodule \"lib\"]\n\tpath = vendor/lib\n",
        )
        .unwrap();
        assert_eq!(detect_layout(&single), WorkspaceLayout::Single);

        let wrapper = temp("wrapper");
        std::fs::create_dir_all(wrapper.join(".git")).unwrap();
        std::fs::create_dir_all(wrapper.join("repos/app/.git")).unwrap();
        assert_eq!(detect_layout(&wrapper), WorkspaceLayout::Wrapper);
        let _ = std::fs::remove_dir_all(single);
        let _ = std::fs::remove_dir_all(wrapper);
    }

    #[test]
    fn lists_a_wrapper_s_github_repos_once_each() {
        let root = temp("slugs");
        git(&root, &["init", "-q", "-b", "main"]);
        git(&root, &["remote", "add", "origin", "https://github.com/north/monorepo.git"]);
        for (dir, url) in [
            ("repos/engine", "git@github.com:north/engine.git"),
            ("tasks/cache", "https://github.com/NORTH/ENGINE"),
            ("repos/tools", "https://gitlab.com/north/tools.git"),
        ] {
            let repo = root.join(dir);
            std::fs::create_dir_all(&repo).unwrap();
            git(&repo, &["init", "-q", "-b", "main"]);
            git(&repo, &["remote", "add", "origin", url]);
        }
        std::fs::create_dir_all(root.join("node_modules/pkg/.git")).unwrap();

        assert_eq!(nested_repos(&root, 10).len(), 3);
        assert_eq!(nested_repos(&root, 1).len(), 1);
        // Same GitHub remote in two checkouts with different casing deduplicates to one slug; non-GitHub is skipped.
        let slugs = project_github_slugs(&root, WorkspaceLayout::Wrapper);
        assert_eq!(slugs.len(), 2, "{slugs:?}");
        assert_eq!(slugs[0], "north/monorepo");
        assert!(slugs[1].eq_ignore_ascii_case("north/engine"));
        assert_eq!(project_github_slugs(&root, WorkspaceLayout::Single), vec!["north/monorepo"]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn scope_follows_the_default_branch() {
        assert_eq!(repo_scope(Some("dev/retry"), Some("master")), RepoScope::Own);
        assert_eq!(
            repo_scope(Some("master"), Some("master")),
            RepoScope::Shared
        );
        assert_eq!(repo_scope(Some("main"), None), RepoScope::Shared);
        assert_eq!(repo_scope(Some("develop"), Some("main")), RepoScope::Own);
        assert_eq!(repo_scope(None, Some("main")), RepoScope::Shared);
    }

    #[test]
    fn reads_branches_and_labels_tasks_for_linked_worktrees() {
        let root = temp("worktree");
        let main = root.join("repos/frontend");
        std::fs::create_dir_all(&main).unwrap();
        git(&main, &["init", "-q", "-b", "master"]);
        std::fs::write(main.join("a.txt"), "a\n").unwrap();
        git(&main, &["add", "."]);
        git(&main, &["commit", "-q", "-m", "init"]);
        let wt = root.join("worktrees/auth-refresh/frontend");
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "dev/auth-refresh",
                wt.to_str().unwrap(),
            ],
        );
        std::fs::create_dir_all(main.join(".git/refs/remotes/origin")).unwrap();
        std::fs::write(
            main.join(".git/refs/remotes/origin/HEAD"),
            "ref: refs/remotes/origin/master\n",
        )
        .unwrap();

        assert_eq!(current_branch_fast(&main).as_deref(), Some("master"));
        assert_eq!(current_branch_fast(&wt).as_deref(), Some("dev/auth-refresh"));
        assert_eq!(default_branch_fast(&wt).as_deref(), Some("master"));
        assert_eq!(worktree_task_label(&wt, &root).as_deref(), Some("auth-refresh"));
        assert_eq!(worktree_task_label(&main, &root), None);

        git(&main, &["remote", "add", "origin", "https://github.com/maple/frontend.git"]);
        assert_eq!(origin_url_fast(&wt).as_deref(), Some("https://github.com/maple/frontend.git"));
        assert_eq!(
            repo_git_identity(&wt),
            (Some("maple/frontend".to_string()), Some("dev/auth-refresh".to_string()))
        );
        assert_eq!(repo_git_identity(&main), (Some("maple/frontend".to_string()), None));
        let repos = vec![normalize_path(&main), normalize_path(&wt), normalize_path(&wt)];
        let own: Vec<String> = session_own_branches(&repos).into_iter().map(|b| b.branch).collect();
        assert_eq!(own, vec!["dev/auth-refresh"]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn wrapper_changes_keep_task_work_and_only_the_sessions_files_in_shared_checkouts() {
        let root = temp("changes");
        let handbook = root.join("repos/handbook");
        std::fs::create_dir_all(&handbook).unwrap();
        git(&handbook, &["init", "-q", "-b", "main"]);
        std::fs::write(handbook.join("mine.md"), "a\n").unwrap();
        std::fs::write(handbook.join("theirs.md"), "a\n").unwrap();
        git(&handbook, &["add", "."]);
        git(&handbook, &["commit", "-q", "-m", "init"]);
        git(
            &handbook,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "dev/cache-ttl",
                root.join("worktrees/cache-ttl/handbook").to_str().unwrap(),
            ],
        );
        let task = root.join("worktrees/cache-ttl/handbook");
        std::fs::write(handbook.join("mine.md"), "a\nb\n").unwrap();
        std::fs::write(handbook.join("theirs.md"), "a\nc\n").unwrap();
        std::fs::write(task.join("code.md"), "x\n").unwrap();

        let touched: HashSet<String> = [path_norm_key(&normalize_path(&handbook.join("mine.md")))]
            .into_iter()
            .collect();
        let repos = vec![normalize_path(&task), normalize_path(&handbook)];
        let reports = changes(&repos, &root, DiffMode::Working, &touched);
        assert_eq!(reports.len(), 2);
        assert_eq!(reports[0].task.as_deref(), Some("cache-ttl"));
        assert_eq!(reports[0].scope.as_deref(), Some("own"));
        assert_eq!(reports[1].scope.as_deref(), Some("shared"));
        let shared: Vec<&str> = reports[1]
            .files
            .iter()
            .map(|f| f.rel_path.as_str())
            .collect();
        assert_eq!(shared, vec!["mine.md"]);

        let work = work_line(&repos, &root, &touched).expect("work");
        assert_eq!(
            (work.label.as_str(), work.extra, work.probed_at),
            ("cache-ttl", 0, 7)
        );
        // The shared checkout written most recently still does not outrank the task.
        let shared_first = vec![normalize_path(&handbook), normalize_path(&task)];
        let work = work_line(&shared_first, &root, &touched).expect("work");
        assert_eq!((work.label.as_str(), work.extra), ("cache-ttl", 0));
        let shared_only = vec![normalize_path(&handbook)];
        let work = work_line(&shared_only, &root, &touched).expect("work");
        assert_eq!((work.label.as_str(), work.extra), ("repos/handbook", 0));
        assert!(work_line(&[], &root, &touched).is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn wrapper_working_mode_keeps_clean_task_worktree_label_and_drops_clean_shared_repo() {
        let root = temp("clean-working");
        let handbook = root.join("repos/handbook");
        std::fs::create_dir_all(&handbook).unwrap();
        git(&handbook, &["init", "-q", "-b", "main"]);
        std::fs::write(handbook.join("a.md"), "one\n").unwrap();
        git(&handbook, &["add", "."]);
        git(&handbook, &["commit", "-q", "-m", "init"]);
        let task = root.join("worktrees/clean-task/handbook");
        git(
            &handbook,
            &["worktree", "add", "-q", "-b", "feat/clean-task", task.to_str().unwrap()],
        );
        // Commit branch work so the task worktree has Branch changes but a clean working tree.
        std::fs::write(task.join("committed.md"), "line1\nline2\nline3\n").unwrap();
        git(&task, &["add", "."]);
        git(&task, &["commit", "-q", "-m", "branch work"]);

        let empty_touched = HashSet::new();
        let repos = vec![normalize_path(&task), normalize_path(&handbook)];

        // Branch mode reports the committed lines; shared clean repo is dropped.
        let branch_reports = changes(&repos, &root, DiffMode::Branch, &empty_touched);
        assert_eq!(branch_reports.len(), 1);
        assert_eq!(branch_reports[0].total_insertions, 3);
        let branch_work = work_line_in(&repos, &root, DiffMode::Branch, &empty_touched).expect("branch work");
        assert_eq!((branch_work.label.as_str(), branch_work.files, branch_work.insertions), ("clean-task", 1, 3));

        // Working mode keeps the own task worktree with 0 changes (label preserved, counts zero) and drops shared.
        let working_reports = changes(&repos, &root, DiffMode::Working, &empty_touched);
        assert_eq!(working_reports.len(), 1);
        assert_eq!(working_reports[0].task.as_deref(), Some("clean-task"));
        assert!(working_reports[0].files.is_empty());
        assert_eq!((working_reports[0].total_insertions, working_reports[0].total_deletions), (0, 0));
        let working_work = work_line_in(&repos, &root, DiffMode::Working, &empty_touched).expect("working work");
        assert_eq!(
            (working_work.label.as_str(), working_work.files, working_work.insertions, working_work.deletions),
            ("clean-task", 0, 0, 0)
        );

        // Shared-only clean repo still disappears in Working mode.
        assert!(changes(&[normalize_path(&handbook)], &root, DiffMode::Working, &empty_touched).is_empty());
        assert!(work_line_in(&[normalize_path(&handbook)], &root, DiffMode::Working, &empty_touched).is_none());

        // Adding uncommitted edits shows only those uncommitted lines in Working mode vs full branch total in Branch.
        std::fs::write(task.join("wip.md"), "wip\n").unwrap();
        let working_dirty = work_line_in(&repos, &root, DiffMode::Working, &empty_touched).expect("dirty working");
        assert_eq!((working_dirty.files, working_dirty.insertions), (1, 1));
        let branch_dirty = work_line_in(&repos, &root, DiffMode::Branch, &empty_touched).expect("dirty branch");
        assert_eq!((branch_dirty.files, branch_dirty.insertions), (2, 4));

        let _ = std::fs::remove_dir_all(root);
    }
}
