//! Git step pack: `git.worktree` (isolated detached scratch worktrees with guaranteed cleanup).
//!
//! Scratch worktrees live strictly under `<data_dir>/workflow-worktrees/<run_id>/` (never inside
//! the target project directory), are always created with `git worktree add --detach` so local
//! branches and working trees are never touched, persist a tiny sidecar metadata JSON for boot
//! orphan sweeping, and are automatically removed & pruned when the run settles or cancels.

use super::ServerStepPack;
use crate::workflow_runner::StepRuntime;
use eliv_core::config::normalize_path;
use eliv_core::db::Db;
use eliv_core::types::now_ms;
use eliv_core::workspace::{WorkspaceLayout, detect_layout, nested_repos, repo_git_identity};
use eliv_core::workflows::WorkflowRunStatus;
use eliv_workflow::{BoxFuture, StepContext, StepOutcome};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tracing::warn;

const GIT_WORKTREE_TIMEOUT: Duration = Duration::from_secs(120);
const GIT_MAX_OUTPUT_BYTES: usize = 32 * 1024;
const WORKTREE_ROOT_DIR: &str = "workflow-worktrees";
const SIDECAR_PREFIX: &str = ".eliv-worktree-";
const ORPHAN_KEEP_ON_FAILURE_TTL_MS: i64 = 24 * 60 * 60 * 1000;

/// Metadata for an active scratch worktree managed by ELIV.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ScratchWorktreeHandle {
    pub run_id: String,
    pub node_id: String,
    pub repo_root: String,
    pub worktree_path: String,
    pub metadata_path: String,
    pub keep_on_failure: bool,
    pub created_at_ms: i64,
}

pub(crate) struct GitStepPack;

impl ServerStepPack for GitStepPack {
    fn pack_id(&self) -> &'static str {
        "git"
    }

    fn handles(&self, node_kind: &str) -> bool {
        node_kind == "git.worktree"
    }

    fn execute<'a>(
        &'a self,
        runtime: &'a StepRuntime,
        ctx: &'a StepContext,
    ) -> BoxFuture<'a, StepOutcome> {
        Box::pin(async move {
            match ctx.node_kind.as_str() {
                "git.worktree" => run_git_worktree(runtime, ctx).await,
                other => StepOutcome::Failed {
                    error: format!("Unsupported git step kind '{other}'"),
                    trace: None,
                },
            }
        })
    }
}

async fn run_git_worktree(runtime: &StepRuntime, ctx: &StepContext) -> StepOutcome {
    let git_ref = ctx
        .inputs
        .get("git_ref")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    if !git_ref.is_empty()
        && let Err(err) = validate_git_ref(&git_ref)
    {
        return StepOutcome::Failed {
            error: err,
            trace: None,
        };
    }

    let remote = ctx
        .inputs
        .get("remote")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("origin")
        .to_string();
    if let Err(err) = validate_git_remote(&remote) {
        return StepOutcome::Failed {
            error: err,
            trace: None,
        };
    }

    let pr_number = ctx
        .inputs
        .get("pr_number")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let repo_hint = ctx
        .inputs
        .get("repo")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let fetch_if_missing = ctx
        .inputs
        .get("fetch_if_missing")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let keep_on_failure = ctx
        .inputs
        .get("keep_on_failure")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let project = match runtime.resolve_project(ctx) {
        Ok(p) => p,
        Err(err) => {
            return StepOutcome::Failed {
                error: err,
                trace: None,
            };
        }
    };

    let data_dir = runtime.state.data_dir.clone();
    let run_id = ctx.run_id.clone();
    let node_id = ctx.node_id.clone();
    let project_root = PathBuf::from(&project.root_path);

    let created = tokio::task::spawn_blocking(move || {
        let repo_root = resolve_git_repo_root(&project_root, repo_hint.as_deref())?;
        create_scratch_worktree_sync(CreateWorktreeParams {
            data_dir: &data_dir,
            run_id: &run_id,
            node_id: &node_id,
            repo_root: &repo_root,
            git_ref: &git_ref,
            pr_number,
            remote: &remote,
            fetch_if_missing,
            keep_on_failure,
        })
    })
    .await;

    match created {
        Ok(Ok(outcome)) => {
            runtime
                .coordinator
                .register_scratch_worktree(&ctx.run_id, outcome.handle.clone());
            StepOutcome::Completed {
                selected_ports: vec!["out".to_string()],
                output: json!({
                    "path": outcome.handle.worktree_path,
                    "commit": outcome.commit,
                    "repo_root": outcome.handle.repo_root,
                    "cleanup_registered": true,
                }),
                trace: Some(json!({
                    "worktree_path": outcome.handle.worktree_path,
                    "commit": outcome.commit,
                    "repo_root": outcome.handle.repo_root,
                    "fetched": outcome.fetched,
                    "keep_on_failure": outcome.handle.keep_on_failure,
                })),
                turns_used: 0,
                input_tokens: 0,
                output_tokens: 0,
                est_cost_cents: 0,
                session_id: None,
            }
        }
        Ok(Err(WorktreeError::Config(msg))) => StepOutcome::Failed {
            error: msg,
            trace: None,
        },
        Ok(Err(WorktreeError::Git(msg))) => StepOutcome::Completed {
            selected_ports: vec!["error".to_string()],
            output: json!({
                "path": "",
                "commit": "",
                "repo_root": "",
                "cleanup_registered": false,
                "error": msg,
            }),
            trace: Some(json!({ "error": msg })),
            turns_used: 0,
            input_tokens: 0,
            output_tokens: 0,
            est_cost_cents: 0,
            session_id: None,
        },
        Err(join_err) => StepOutcome::Failed {
            error: format!("git.worktree task failed: {join_err}"),
            trace: None,
        },
    }
}

/// Directory containing all scratch worktrees belonging to `run_id`.
pub(crate) fn run_worktrees_dir(data_dir: &Path, run_id: &str) -> PathBuf {
    data_dir.join(WORKTREE_ROOT_DIR).join(sanitize_slug(run_id))
}

#[derive(Debug)]
enum WorktreeError {
    Config(String),
    Git(String),
}

struct CreateWorktreeParams<'a> {
    data_dir: &'a Path,
    run_id: &'a str,
    node_id: &'a str,
    repo_root: &'a Path,
    git_ref: &'a str,
    pr_number: u64,
    remote: &'a str,
    fetch_if_missing: bool,
    keep_on_failure: bool,
}

struct CreatedWorktree {
    handle: ScratchWorktreeHandle,
    commit: String,
    fetched: bool,
}

fn create_scratch_worktree_sync(
    params: CreateWorktreeParams<'_>,
) -> Result<CreatedWorktree, WorktreeError> {
    let (commit, fetched) = resolve_target_commit(
        params.repo_root,
        params.git_ref,
        params.pr_number,
        params.remote,
        params.fetch_if_missing,
    )?;

    let run_dir = run_worktrees_dir(params.data_dir, params.run_id);
    std::fs::create_dir_all(&run_dir)
        .map_err(|e| WorktreeError::Git(format!("Failed to create scratch worktree directory: {e}")))?;

    let token = ulid::Ulid::new().to_string().to_lowercase();
    let short_id: String = token.chars().take(10).collect();
    let dir_name = format!("{}-{short_id}", sanitize_slug(params.node_id));
    let worktree_dir = run_dir.join(&dir_name);
    let metadata_file = run_dir.join(format!("{SIDECAR_PREFIX}{dir_name}.json"));

    let wt_str = worktree_dir.to_string_lossy().into_owned();
    run_git_command(
        params.repo_root,
        &["worktree", "add", "--detach", &wt_str, &commit],
        GIT_WORKTREE_TIMEOUT,
    )
    .map_err(WorktreeError::Git)?;

    let handle = ScratchWorktreeHandle {
        run_id: params.run_id.to_string(),
        node_id: params.node_id.to_string(),
        repo_root: normalize_path(params.repo_root),
        worktree_path: normalize_path(&worktree_dir),
        metadata_path: normalize_path(&metadata_file),
        keep_on_failure: params.keep_on_failure,
        created_at_ms: now_ms(),
    };

    if let Err(err) = write_sidecar(&metadata_file, &handle) {
        remove_scratch_worktree_sync(&handle);
        return Err(WorktreeError::Git(format!(
            "Failed to write scratch worktree metadata: {err}"
        )));
    }

    Ok(CreatedWorktree {
        handle,
        commit,
        fetched,
    })
}

fn resolve_target_commit(
    repo_root: &Path,
    git_ref: &str,
    pr_number: u64,
    remote: &str,
    fetch_if_missing: bool,
) -> Result<(String, bool), WorktreeError> {
    if git_ref.is_empty() && pr_number == 0 {
        let sha = rev_parse_commit(repo_root, "HEAD")
            .map_err(|e| WorktreeError::Git(format!("Failed to resolve HEAD commit: {e}")))?;
        return Ok((sha, false));
    }

    if !git_ref.is_empty()
        && let Ok(sha) = rev_parse_commit(repo_root, git_ref)
    {
        return Ok((sha, false));
    }

    if !fetch_if_missing {
        if pr_number > 0 {
            let pr_ref = format!("refs/pull/{pr_number}/head");
            if let Ok(sha) = rev_parse_commit(repo_root, &pr_ref) {
                return Ok((sha, false));
            }
        }
        return Err(WorktreeError::Git(format!(
            "Target ref '{}' is not present locally and fetch_if_missing is disabled",
            if git_ref.is_empty() {
                format!("PR #{pr_number}")
            } else {
                git_ref.to_string()
            }
        )));
    }

    if pr_number > 0 {
        let refspec = format!("pull/{pr_number}/head");
        run_git_command(
            repo_root,
            &["fetch", "--no-tags", remote, &refspec],
            GIT_WORKTREE_TIMEOUT,
        )
        .map_err(|e| {
            WorktreeError::Git(format!(
                "Failed to fetch PR #{pr_number} from '{remote}': {e}"
            ))
        })?;
        if !git_ref.is_empty()
            && let Ok(sha) = rev_parse_commit(repo_root, git_ref)
        {
            return Ok((sha, true));
        }
        let sha = rev_parse_commit(repo_root, "FETCH_HEAD")
            .map_err(|e| WorktreeError::Git(format!("Failed to resolve fetched PR #{pr_number}: {e}")))?;
        return Ok((sha, true));
    }

    run_git_command(
        repo_root,
        &["fetch", "--no-tags", remote, git_ref],
        GIT_WORKTREE_TIMEOUT,
    )
    .map_err(|e| WorktreeError::Git(format!("Failed to fetch '{git_ref}' from '{remote}': {e}")))?;

    if let Ok(sha) = rev_parse_commit(repo_root, git_ref) {
        return Ok((sha, true));
    }
    let sha = rev_parse_commit(repo_root, "FETCH_HEAD")
        .map_err(|e| WorktreeError::Git(format!("Failed to resolve fetched ref '{git_ref}': {e}")))?;
    Ok((sha, true))
}

fn rev_parse_commit(repo_root: &Path, spec: &str) -> Result<String, String> {
    let target = format!("{spec}^{{commit}}");
    let out = run_git_command(
        repo_root,
        &["--no-optional-locks", "rev-parse", "--verify", "--quiet", &target],
        Duration::from_secs(15),
    )?;
    let sha = out.trim().to_string();
    if sha.len() < 7 {
        return Err(format!("Unexpected commit SHA '{sha}' for '{spec}'"));
    }
    Ok(sha)
}

fn resolve_git_repo_root(project_root: &Path, repo_hint: Option<&str>) -> Result<PathBuf, WorktreeError> {
    if !project_root.is_dir() {
        return Err(WorktreeError::Config(format!(
            "Project root does not exist: {}",
            project_root.display()
        )));
    }
    let layout = detect_layout(project_root);

    if let Some(hint) = repo_hint {
        // 1. Subfolder relative to project root (strictly canonicalized inside project root).
        let candidate = project_root.join(hint);
        if candidate.is_dir()
            && let (Ok(canon_root), Ok(canon_cand)) =
                (std::fs::canonicalize(project_root), std::fs::canonicalize(&candidate))
            && canon_cand.starts_with(&canon_root)
            && canon_cand.join(".git").exists()
        {
            return Ok(canon_cand);
        }

        // 2. Match project root's own GitHub slug (`owner/name`) or folder name.
        if project_root.join(".git").exists() {
            let (slug, _) = repo_git_identity(project_root);
            let name_match = project_root
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(hint));
            if name_match
                || slug
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case(hint))
            {
                return Ok(project_root.to_path_buf());
            }
        }

        // 3. Match any nested repo inside a wrapper workspace by basename or GitHub slug.
        if layout == WorkspaceLayout::Wrapper {
            for nested in nested_repos(project_root, 40) {
                let name_match = nested
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(hint));
                let (slug, _) = repo_git_identity(&nested);
                if name_match
                    || slug
                        .as_deref()
                        .is_some_and(|s| s.eq_ignore_ascii_case(hint))
                {
                    return Ok(nested);
                }
            }
        }

        return Err(WorktreeError::Config(format!(
            "Git repository '{hint}' was not found inside project '{}'",
            project_root.display()
        )));
    }

    if project_root.join(".git").exists() {
        return Ok(project_root.to_path_buf());
    }
    if layout == WorkspaceLayout::Wrapper {
        let nested = nested_repos(project_root, 40);
        if nested.len() == 1 {
            return Ok(nested.into_iter().next().expect("len == 1"));
        }
        return Err(WorktreeError::Config(
            "Wrapper workspace has multiple nested repos; set the 'repo' input on git.worktree"
                .to_string(),
        ));
    }

    // Subdirectory inside a git repository fallback.
    if let Ok(top) = run_git_command(
        project_root,
        &["--no-optional-locks", "rev-parse", "--show-toplevel"],
        Duration::from_secs(10),
    ) {
        let trimmed = top.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_dir() {
                return Ok(p);
            }
        }
    }

    Err(WorktreeError::Config(format!(
        "Project '{}' is not a git repository",
        project_root.display()
    )))
}

/// Removes a scratch worktree cleanly via `git worktree remove --force` + `prune` + filesystem
/// fallback and deletes its sidecar metadata file. Safe to call multiple times.
pub(crate) fn remove_scratch_worktree_sync(handle: &ScratchWorktreeHandle) {
    let repo_root = Path::new(&handle.repo_root);
    let wt_path = Path::new(&handle.worktree_path);

    if repo_root.is_dir() {
        let _ = run_git_command(
            repo_root,
            &[
                "--no-optional-locks",
                "worktree",
                "remove",
                "--force",
                &handle.worktree_path,
            ],
            Duration::from_secs(30),
        );
        let _ = run_git_command(
            repo_root,
            &["--no-optional-locks", "worktree", "prune"],
            Duration::from_secs(30),
        );
    }

    if wt_path.exists()
        && let Err(err) = remove_dir_all_best_effort(wt_path)
    {
        warn!(
            path = %handle.worktree_path,
            error = %err,
            "failed to remove scratch worktree directory"
        );
    }

    let meta_path = Path::new(&handle.metadata_path);
    let _ = std::fs::remove_file(meta_path);

    if let Some(parent) = meta_path.parent() {
        // Removes run folder only if empty.
        let _ = std::fs::remove_dir(parent);
    }
}

/// Sweeps `<data_dir>/workflow-worktrees/` on daemon boot, removing any orphaned scratch
/// worktrees whose workflow run is terminal, missing, or past the `keep_on_failure` TTL.
/// Preserves worktrees belonging to `running` or `waiting_approval` runs intact.
pub(crate) fn cleanup_orphaned_worktrees_sync(data_dir: &Path, db: &Db) -> usize {
    let root = data_dir.join(WORKTREE_ROOT_DIR);
    let Ok(run_dirs) = std::fs::read_dir(&root) else {
        return 0;
    };
    let now = now_ms();
    let mut removed = 0usize;

    for run_entry in run_dirs.flatten() {
        let run_dir = run_entry.path();
        if !run_dir.is_dir() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&run_dir) else {
            continue;
        };
        for item in entries.flatten() {
            let path = item.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !name.starts_with(SIDECAR_PREFIX) || !name.ends_with(".json") {
                continue;
            }
            let Ok(raw) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(handle) = serde_json::from_str::<ScratchWorktreeHandle>(&raw) else {
                let _ = std::fs::remove_file(&path);
                continue;
            };

            let should_remove = match db.get_workflow_run(&handle.run_id).ok().flatten() {
                None => true,
                Some(run) => match run.status {
                    WorkflowRunStatus::Queued
                    | WorkflowRunStatus::Running
                    | WorkflowRunStatus::WaitingApproval => false,
                    WorkflowRunStatus::Succeeded | WorkflowRunStatus::Cancelled => true,
                    WorkflowRunStatus::Failed => {
                        !handle.keep_on_failure
                            || now.saturating_sub(handle.created_at_ms)
                                >= ORPHAN_KEEP_ON_FAILURE_TTL_MS
                    }
                },
            };

            if should_remove {
                remove_scratch_worktree_sync(&handle);
                removed += 1;
            }
        }
        // Clean up empty run directory if nothing remains.
        let _ = std::fs::remove_dir(&run_dir);
    }
    removed
}

fn write_sidecar(path: &Path, handle: &ScratchWorktreeHandle) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(handle)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    std::fs::write(path, json)
}

#[allow(clippy::permissions_set_readonly_false)]
fn remove_dir_all_best_effort(path: &Path) -> std::io::Result<()> {
    if std::fs::remove_dir_all(path).is_ok() {
        return Ok(());
    }
    // Windows git files can occasionally be marked read-only; clear and retry once.
    clear_readonly_recursive(path);
    std::fs::remove_dir_all(path)
}

#[allow(clippy::permissions_set_readonly_false)]
fn clear_readonly_recursive(path: &Path) {
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            perms.set_readonly(false);
            let _ = std::fs::set_permissions(path, perms);
        }
        if meta.file_type().is_dir()
            && let Ok(entries) = std::fs::read_dir(path)
        {
            for entry in entries.flatten() {
                clear_readonly_recursive(&entry.path());
            }
        }
    }
}

pub(crate) fn validate_git_ref(raw: &str) -> Result<&str, String> {
    let s = raw.trim();
    if s.is_empty() || s.len() > 256 {
        return Err("git_ref must be between 1 and 256 characters".to_string());
    }
    if s.starts_with('-') {
        return Err(format!("Invalid git_ref '{s}': must not start with '-'"));
    }
    if s.contains("..")
        || s.contains("@{")
        || s.contains('\\')
        || s.chars().any(|c| {
            c.is_control()
                || c.is_whitespace()
                || matches!(c, ':' | '?' | '*' | '[' | '~' | '^')
        })
    {
        return Err(format!("Invalid git_ref '{s}': contains disallowed characters"));
    }
    Ok(s)
}

pub(crate) fn validate_git_remote(raw: &str) -> Result<&str, String> {
    let s = raw.trim();
    if s.is_empty() || s.len() > 128 {
        return Err("git remote name must be between 1 and 128 characters".to_string());
    }
    if s.starts_with('-')
        || s.contains("..")
        || s.contains('/')
        || s.contains('\\')
        || s.chars().any(|c| c.is_control() || c.is_whitespace() || c == ':')
    {
        return Err(format!("Invalid git remote name '{s}'"));
    }
    Ok(s)
}

fn sanitize_slug(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(32));
    for ch in raw.chars() {
        if out.len() >= 32 {
            break;
        }
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "wt".to_string()
    } else {
        trimmed
    }
}

fn run_git_command(cwd: &Path, args: &[&str], timeout: Duration) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(cwd)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn git: {e}"))?;
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();

    let out_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = stdout {
            let _ = r.take(GIT_MAX_OUTPUT_BYTES as u64).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let err_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = stderr {
            let _ = r.take(GIT_MAX_OUTPUT_BYTES as u64).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("git {} timed out after {}s", args.join(" "), timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => return Err(format!("Failed waiting for git: {e}")),
        }
    };

    let stdout_text = out_thread.join().unwrap_or_default();
    let stderr_text = err_thread.join().unwrap_or_default();

    if status.success() {
        Ok(stdout_text)
    } else {
        let detail = if stderr_text.trim().is_empty() {
            stdout_text.trim()
        } else {
            stderr_text.trim()
        };
        Err(if detail.is_empty() {
            format!("git exited with status {:?}", status.code())
        } else {
            detail.to_string()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eliv_core::workflows::{NewWorkflowRun, WorkflowTriggerKind};

    fn git_ok(dir: &Path, args: &[&str]) -> String {
        run_git_command(dir, args, Duration::from_secs(30))
            .unwrap_or_else(|e| panic!("git {:?} in {} failed: {e}", args, dir.display()))
    }

    #[test]
    fn validates_git_refs_and_remotes_strictly() {
        assert!(validate_git_ref("HEAD").is_ok());
        assert!(validate_git_ref("0123456789abcdef").is_ok());
        assert!(validate_git_ref("refs/pull/42/head").is_ok());
        assert!(validate_git_ref("feat/my-branch_1.0").is_ok());

        assert!(validate_git_ref("--upload-pack=evil").is_err());
        assert!(validate_git_ref("-c").is_err());
        assert!(validate_git_ref("main..head").is_err());
        assert!(validate_git_ref("HEAD@{0}").is_err());
        assert!(validate_git_ref("bad ref").is_err());
        assert!(validate_git_ref("bad\nref").is_err());

        assert!(validate_git_remote("origin").is_ok());
        assert!(validate_git_remote("upstream").is_ok());
        assert!(validate_git_remote("-o").is_err());
        assert!(validate_git_remote("../evil").is_err());
    }

    #[test]
    fn scratch_worktree_fetches_pr_head_detached_leaves_clone_clean_and_cleans_up() {
        let tmp = std::env::temp_dir().join(format!(
            "eliv-git-wt-unit-{}",
            ulid::Ulid::new().to_string().to_lowercase()
        ));
        let remote_bare = tmp.join("remote.git");
        let author = tmp.join("author");
        let clone_dir = tmp.join("clone");
        let data_dir = tmp.join("data");
        std::fs::create_dir_all(&remote_bare).unwrap();
        std::fs::create_dir_all(&author).unwrap();
        std::fs::create_dir_all(&data_dir).unwrap();

        git_ok(&remote_bare, &["init", "--bare"]);
        git_ok(&author, &["init"]);
        git_ok(&author, &["config", "user.name", "Test"]);
        git_ok(&author, &["config", "user.email", "test@example.com"]);
        std::fs::write(author.join("README.md"), "base main\n").unwrap();
        git_ok(&author, &["add", "."]);
        git_ok(&author, &["commit", "-m", "initial"]);
        let base_branch = git_ok(&author, &["rev-parse", "--abbrev-ref", "HEAD"])
            .trim()
            .to_string();
        let remote_str = remote_bare.to_string_lossy().into_owned();
        git_ok(&author, &["remote", "add", "origin", &remote_str]);
        git_ok(&author, &["push", "origin", &base_branch]);

        // Clone base into working repo BEFORE PR commit exists
        git_ok(
            &tmp,
            &["clone", &remote_str, &clone_dir.to_string_lossy()],
        );
        let clone_head_before = git_ok(&clone_dir, &["rev-parse", "HEAD"]).trim().to_string();

        // Push a PR commit solely under refs/pull/42/head on the bare remote
        git_ok(&author, &["checkout", "-b", "pr-branch"]);
        std::fs::write(author.join("PR_FEATURE.txt"), "hello from PR #42\n").unwrap();
        git_ok(&author, &["add", "."]);
        git_ok(&author, &["commit", "-m", "pr 42 change"]);
        let pr_sha = git_ok(&author, &["rev-parse", "HEAD"]).trim().to_string();
        git_ok(&author, &["push", "origin", "HEAD:refs/pull/42/head"]);

        // Create detached scratch worktree for PR #42
        let created = create_scratch_worktree_sync(CreateWorktreeParams {
            data_dir: &data_dir,
            run_id: "run-pr-42",
            node_id: "wt_pr",
            repo_root: &clone_dir,
            git_ref: "",
            pr_number: 42,
            remote: "origin",
            fetch_if_missing: true,
            keep_on_failure: false,
        })
        .expect("worktree checkout should succeed");

        assert!(created.fetched);
        assert_eq!(created.commit, pr_sha);
        let wt_path = PathBuf::from(&created.handle.worktree_path);
        assert!(wt_path.is_dir());
        assert!(wt_path.starts_with(data_dir.join(WORKTREE_ROOT_DIR)));
        assert_eq!(
            std::fs::read_to_string(wt_path.join("PR_FEATURE.txt"))
                .unwrap()
                .trim(),
            "hello from PR #42"
        );

        // Source clone working tree and HEAD remain 100% untouched!
        assert_eq!(
            git_ok(&clone_dir, &["rev-parse", "HEAD"]).trim(),
            clone_head_before
        );
        assert!(!clone_dir.join("PR_FEATURE.txt").exists());
        assert!(git_ok(&clone_dir, &["status", "--porcelain"]).trim().is_empty());

        // Orphan sweeper preserves worktree while run is WaitingApproval, then removes once Succeeded.
        let db = Db::open_in_memory().unwrap();
        db.create_workflow_run(NewWorkflowRun {
            id: "run-pr-42".into(),
            binding_id: None,
            template_id: "tpl-1".into(),
            project_id: None,
            trigger_kind: WorkflowTriggerKind::Action,
            trigger_summary: "PR #42".into(),
            trigger_payload: json!({}),
            attachments: vec![],
            dry_run: false,
            status: WorkflowRunStatus::WaitingApproval,
            graph_snapshot: "{}".into(),
        })
        .unwrap();
        assert_eq!(cleanup_orphaned_worktrees_sync(&data_dir, &db), 0);
        assert!(wt_path.is_dir());

        db.update_workflow_run_status("run-pr-42", WorkflowRunStatus::Succeeded, None)
            .unwrap();
        assert_eq!(cleanup_orphaned_worktrees_sync(&data_dir, &db), 1);
        assert!(!wt_path.exists());
        assert!(!Path::new(&created.handle.metadata_path).exists());

        let wt_list = git_ok(&clone_dir, &["worktree", "list"]);
        assert!(!wt_list.contains(&created.handle.worktree_path));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
