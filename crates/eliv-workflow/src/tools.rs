//! Built-in read-only workspace tools (`fs.workspace`, `git.read`, `gh.pr.read`) for Direct API
//! agent nodes.
//!
//! All tools enforce ELIV's large-repo safety and security invariants:
//! - Symlink-canonicalized path boundary checks rejecting any escape outside the bound project root
//! - Zero recursive directory watchers; bounded walks skipping `.git`, `node_modules`, and `target`
//! - Every `git` invocation passes `--no-optional-locks` and runs off async worker threads
//! - Zero working-tree checkout churn for PR reads (`gh` / `git show <rev>:<path>`)

use crate::expr::glob_match;
use eliv_core::workspace::{WorkspaceLayout, detect_layout};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use thiserror::Error;

pub const DEFAULT_MAX_FILE_BYTES: usize = 64 * 1024;
pub const MAX_ALLOWED_FILE_BYTES: usize = 512 * 1024;
pub const DEFAULT_MAX_LIST_ENTRIES: usize = 200;
pub const MAX_ALLOWED_LIST_ENTRIES: usize = 1_000;
pub const DEFAULT_MAX_GREP_MATCHES: usize = 100;
pub const MAX_GREP_FILE_BYTES: u64 = 512 * 1024;
pub const DEFAULT_MAX_CMD_OUTPUT_BYTES: usize = 128 * 1024;

const SKIPPED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".svelte-kit",
    "__pycache__",
    ".venv",
    "venv",
];

#[derive(Debug, Error)]
pub enum WorkspaceToolError {
    #[error("path escapes workspace boundary: {0}")]
    PathEscape(String),

    #[error("invalid tool argument: {0}")]
    InvalidArg(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("command failed ({status}): {stderr}")]
    CommandFailed { status: i32, stderr: String },
}

#[derive(Debug, Clone)]
pub struct WorkspaceToolScope {
    pub root: PathBuf,
    pub canonical_root: PathBuf,
    pub extra_read_roots: Vec<PathBuf>,
    pub max_file_bytes: usize,
    pub layout: WorkspaceLayout,
}

impl WorkspaceToolScope {
    pub fn new(root: &Path) -> Result<Self, WorkspaceToolError> {
        let canonical_root = fs::canonicalize(root)?;
        let layout = detect_layout(&canonical_root);
        Ok(Self {
            root: root.to_path_buf(),
            canonical_root,
            extra_read_roots: Vec::new(),
            max_file_bytes: DEFAULT_MAX_FILE_BYTES,
            layout,
        })
    }

    pub fn with_extra_read_roots(mut self, roots: Vec<PathBuf>) -> Self {
        self.extra_read_roots = roots
            .into_iter()
            .filter_map(|p| fs::canonicalize(p).ok())
            .collect();
        self
    }

    pub fn with_max_file_bytes(mut self, bytes: usize) -> Self {
        self.max_file_bytes = bytes.clamp(1024, MAX_ALLOWED_FILE_BYTES);
        self
    }

    /// Resolves `rel_or_abs` and verifies via symlink canonicalization that it resides inside
    /// `canonical_root` (or one of `extra_read_roots`).
    pub fn resolve_read_path(&self, raw: &str) -> Result<PathBuf, WorkspaceToolError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(WorkspaceToolError::InvalidArg("Path must not be empty".to_string()));
        }
        let candidate = Path::new(trimmed);
        let joined = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            self.canonical_root.join(candidate)
        };
        let canonical = fs::canonicalize(&joined)?;
        if self.is_within_scope(&canonical) {
            Ok(canonical)
        } else {
            Err(WorkspaceToolError::PathEscape(trimmed.to_string()))
        }
    }

    fn is_within_scope(&self, canonical: &Path) -> bool {
        canonical.starts_with(&self.canonical_root)
            || self
                .extra_read_roots
                .iter()
                .any(|extra| canonical.starts_with(extra))
    }

    /// Resolves a git repository directory inside the workspace (single-repo root or named nested repo
    /// under `repos/<name>` / `<name>` for wrapper workspaces).
    pub fn resolve_repo_dir(&self, repo: Option<&str>) -> Result<PathBuf, WorkspaceToolError> {
        let Some(name) = repo.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(self.canonical_root.clone());
        };
        if Path::new(name)
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
        {
            return Err(WorkspaceToolError::PathEscape(name.to_string()));
        }
        let candidates = [
            self.canonical_root.join(name),
            self.canonical_root.join("repos").join(name),
        ];
        for cand in candidates {
            if cand.is_dir() {
                let canon = fs::canonicalize(&cand)?;
                if self.is_within_scope(&canon) {
                    return Ok(canon);
                }
            }
        }
        Err(WorkspaceToolError::InvalidArg(format!(
            "Repository '{name}' not found inside workspace"
        )))
    }
}

// ---------------------------------------------------------------------------
// fs.workspace (read-only)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadFileResult {
    pub path: String,
    pub content: String,
    pub total_lines: usize,
    pub start_line: usize,
    pub end_line: usize,
    pub truncated: bool,
}

pub fn fs_read_file(
    scope: &WorkspaceToolScope,
    path: &str,
    start_line: Option<usize>,
    end_line: Option<usize>,
) -> Result<ReadFileResult, WorkspaceToolError> {
    let canonical = scope.resolve_read_path(path)?;
    let meta = fs::metadata(&canonical)?;
    if !meta.is_file() {
        return Err(WorkspaceToolError::InvalidArg(format!(
            "'{path}' is not a regular file"
        )));
    }
    let file = File::open(&canonical)?;
    let reader = BufReader::new(file);
    let start = start_line.unwrap_or(1).max(1);
    let max_end = end_line.unwrap_or(usize::MAX);

    let mut content = String::new();
    let mut total_lines = 0usize;
    let mut actual_end = start.saturating_sub(1);
    let mut truncated = false;

    for (idx, line_res) in reader.lines().enumerate() {
        let line_no = idx + 1;
        total_lines = line_no;
        let line = line_res?;
        if line_no < start || line_no > max_end {
            continue;
        }
        let addition = line.len() + 1;
        if content.len() + addition > scope.max_file_bytes {
            truncated = true;
            break;
        }
        if !content.is_empty() {
            content.push('\n');
        }
        content.push_str(&line);
        actual_end = line_no;
    }

    let rel = canonical
        .strip_prefix(&scope.canonical_root)
        .unwrap_or(&canonical)
        .to_string_lossy()
        .replace('\\', "/");

    Ok(ReadFileResult {
        path: rel,
        content,
        total_lines,
        start_line: start,
        end_line: actual_end,
        truncated,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListFilesResult {
    pub files: Vec<String>,
    pub truncated: bool,
}

pub fn fs_list_files(
    scope: &WorkspaceToolScope,
    glob: Option<&str>,
    max_entries: Option<usize>,
) -> Result<ListFilesResult, WorkspaceToolError> {
    let cap = max_entries
        .unwrap_or(DEFAULT_MAX_LIST_ENTRIES)
        .clamp(1, MAX_ALLOWED_LIST_ENTRIES);
    let mut files = Vec::new();
    let mut truncated = false;
    walk_workspace_files(
        &scope.canonical_root,
        &scope.canonical_root,
        glob.map(str::trim).filter(|s| !s.is_empty()),
        cap,
        &mut files,
        &mut truncated,
    )?;
    files.sort();
    Ok(ListFilesResult { files, truncated })
}

fn walk_workspace_files(
    root: &Path,
    dir: &Path,
    glob: Option<&str>,
    cap: usize,
    out: &mut Vec<String>,
    truncated: &mut bool,
) -> Result<(), WorkspaceToolError> {
    let entries = match fs::read_dir(dir) {
        Ok(it) => it,
        Err(_) => return Ok(()),
    };
    let mut children: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|x| x.path())).collect();
    children.sort();
    for path in children {
        if out.len() >= cap {
            *truncated = true;
            return Ok(());
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        // Never traverse symlinks during recursive listing to prevent cycles and boundary escapes.
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if meta.is_dir() {
            if SKIPPED_DIRS.contains(&name) {
                continue;
            }
            walk_workspace_files(root, &path, glob, cap, out, truncated)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if glob.is_none_or(|pat| glob_match(pat, &rel)) {
                out.push(rel);
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrepMatch {
    pub path: String,
    pub line: usize,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrepResult {
    pub matches: Vec<GrepMatch>,
    pub truncated: bool,
}

/// Bounded case-sensitive literal substring search across workspace files (no recursive watchers).
pub fn fs_grep(
    scope: &WorkspaceToolScope,
    pattern: &str,
    glob: Option<&str>,
    max_matches: Option<usize>,
) -> Result<GrepResult, WorkspaceToolError> {
    if pattern.is_empty() {
        return Err(WorkspaceToolError::InvalidArg(
            "Grep pattern must not be empty".to_string(),
        ));
    }
    let cap = max_matches.unwrap_or(DEFAULT_MAX_GREP_MATCHES).clamp(1, 500);
    let listing = fs_list_files(scope, glob, Some(MAX_ALLOWED_LIST_ENTRIES))?;
    let mut matches = Vec::new();
    let mut truncated = listing.truncated;

    for rel in listing.files {
        if matches.len() >= cap {
            truncated = true;
            break;
        }
        let full = scope.canonical_root.join(&rel);
        let Ok(meta) = fs::metadata(&full) else {
            continue;
        };
        if meta.len() > MAX_GREP_FILE_BYTES {
            continue;
        }
        let Ok(file) = File::open(&full) else {
            continue;
        };
        let reader = BufReader::new(file);
        for (idx, line_res) in reader.lines().enumerate() {
            let Ok(line) = line_res else {
                break;
            };
            if line.contains(pattern) {
                matches.push(GrepMatch {
                    path: rel.clone(),
                    line: idx + 1,
                    text: line.chars().take(240).collect(),
                });
                if matches.len() >= cap {
                    truncated = true;
                    break;
                }
            }
        }
    }

    Ok(GrepResult { matches, truncated })
}

// ---------------------------------------------------------------------------
// git.read (lock-free `--no-optional-locks`) & gh.pr.read (zero-checkout)
// ---------------------------------------------------------------------------

fn run_bounded_cmd(program: &str, args: &[&str], cwd: &Path, cap: usize) -> Result<String, WorkspaceToolError> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn()?;
    let mut out_buf = Vec::new();
    if let Some(mut stdout) = child.stdout.take() {
        let mut handle = stdout.by_ref().take((cap + 1) as u64);
        let _ = handle.read_to_end(&mut out_buf);
    }
    let mut err_buf = Vec::new();
    if let Some(mut stderr) = child.stderr.take() {
        let mut handle = stderr.by_ref().take(16 * 1024);
        let _ = handle.read_to_end(&mut err_buf);
    }
    let status = child.wait()?;
    if !status.success() {
        return Err(WorkspaceToolError::CommandFailed {
            status: status.code().unwrap_or(-1),
            stderr: String::from_utf8_lossy(&err_buf).trim().to_string(),
        });
    }
    let truncated = out_buf.len() > cap;
    if truncated {
        out_buf.truncate(cap);
    }
    let mut text = String::from_utf8_lossy(&out_buf).into_owned();
    if truncated {
        text.push_str("\n... [truncated]");
    }
    Ok(text)
}

fn validate_git_ref(raw: &str) -> Result<&str, WorkspaceToolError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') || trimmed.contains('\0') {
        return Err(WorkspaceToolError::InvalidArg(format!(
            "Invalid git reference '{raw}'"
        )));
    }
    Ok(trimmed)
}

pub fn git_status_read(
    scope: &WorkspaceToolScope,
    repo: Option<&str>,
) -> Result<String, WorkspaceToolError> {
    let dir = scope.resolve_repo_dir(repo)?;
    run_bounded_cmd(
        "git",
        &["--no-optional-locks", "status", "--short", "--branch"],
        &dir,
        DEFAULT_MAX_CMD_OUTPUT_BYTES,
    )
}

pub fn git_log_read(
    scope: &WorkspaceToolScope,
    repo: Option<&str>,
    limit: Option<usize>,
) -> Result<String, WorkspaceToolError> {
    let dir = scope.resolve_repo_dir(repo)?;
    let n = limit.unwrap_or(20).clamp(1, 200).to_string();
    run_bounded_cmd(
        "git",
        &["--no-optional-locks", "log", "-n", &n, "--oneline"],
        &dir,
        DEFAULT_MAX_CMD_OUTPUT_BYTES,
    )
}

pub fn git_diff_read(
    scope: &WorkspaceToolScope,
    repo: Option<&str>,
    base: Option<&str>,
    head: Option<&str>,
) -> Result<String, WorkspaceToolError> {
    let dir = scope.resolve_repo_dir(repo)?;
    let mut args: Vec<String> = vec!["--no-optional-locks".into(), "diff".into()];
    if let Some(b) = base.filter(|s| !s.trim().is_empty()) {
        let clean_b = validate_git_ref(b)?;
        if let Some(h) = head.filter(|s| !s.trim().is_empty()) {
            let clean_h = validate_git_ref(h)?;
            args.push(format!("{clean_b}...{clean_h}"));
        } else {
            args.push(clean_b.to_string());
        }
    }
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run_bounded_cmd("git", &refs, &dir, DEFAULT_MAX_CMD_OUTPUT_BYTES)
}

pub fn git_show_read(
    scope: &WorkspaceToolScope,
    repo: Option<&str>,
    rev_path: &str,
) -> Result<String, WorkspaceToolError> {
    let dir = scope.resolve_repo_dir(repo)?;
    let clean = validate_git_ref(rev_path)?;
    run_bounded_cmd(
        "git",
        &["--no-optional-locks", "show", clean],
        &dir,
        scope.max_file_bytes,
    )
}

/// Dispatches a built-in read-only workspace tool call (`fs.workspace`, `git.read`, `gh.pr.read`).
pub fn execute_builtin_tool_sync(
    scope: &WorkspaceToolScope,
    tool_name: &str,
    args: &Value,
) -> Result<Value, WorkspaceToolError> {
    match tool_name {
        "read_file" => {
            let path = args
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| WorkspaceToolError::InvalidArg("missing 'path'".to_string()))?;
            let start = args.get("start_line").and_then(Value::as_u64).map(|v| v as usize);
            let end = args.get("end_line").and_then(Value::as_u64).map(|v| v as usize);
            let res = fs_read_file(scope, path, start, end)?;
            Ok(serde_json::to_value(res).unwrap_or(Value::Null))
        }
        "list_files" => {
            let glob = args.get("glob").and_then(Value::as_str);
            let max = args.get("max_entries").and_then(Value::as_u64).map(|v| v as usize);
            let res = fs_list_files(scope, glob, max)?;
            Ok(serde_json::to_value(res).unwrap_or(Value::Null))
        }
        "grep" => {
            let pat = args
                .get("pattern")
                .and_then(Value::as_str)
                .ok_or_else(|| WorkspaceToolError::InvalidArg("missing 'pattern'".to_string()))?;
            let glob = args.get("glob").and_then(Value::as_str);
            let max = args.get("max_matches").and_then(Value::as_u64).map(|v| v as usize);
            let res = fs_grep(scope, pat, glob, max)?;
            Ok(serde_json::to_value(res).unwrap_or(Value::Null))
        }
        "git_status" => {
            let repo = args.get("repo").and_then(Value::as_str);
            Ok(json!({ "output": git_status_read(scope, repo)? }))
        }
        "git_log" => {
            let repo = args.get("repo").and_then(Value::as_str);
            let limit = args.get("limit").and_then(Value::as_u64).map(|v| v as usize);
            Ok(json!({ "output": git_log_read(scope, repo, limit)? }))
        }
        "git_diff" => {
            let repo = args.get("repo").and_then(Value::as_str);
            let base = args.get("base").and_then(Value::as_str);
            let head = args.get("head").and_then(Value::as_str);
            Ok(json!({ "output": git_diff_read(scope, repo, base, head)? }))
        }
        "git_show" => {
            let repo = args.get("repo").and_then(Value::as_str);
            let rev_path = args
                .get("rev_path")
                .and_then(Value::as_str)
                .ok_or_else(|| WorkspaceToolError::InvalidArg("missing 'rev_path'".to_string()))?;
            Ok(json!({ "output": git_show_read(scope, repo, rev_path)? }))
        }
        "pr_metadata" | "pr_diff" | "pr_comments" => {
            let repo = args
                .get("repo")
                .and_then(Value::as_str)
                .ok_or_else(|| WorkspaceToolError::InvalidArg("missing 'repo'".to_string()))?;
            let number = args
                .get("number")
                .and_then(Value::as_u64)
                .ok_or_else(|| WorkspaceToolError::InvalidArg("missing 'number'".to_string()))?;
            let num_s = number.to_string();
            let output = match tool_name {
                "pr_metadata" => run_bounded_cmd(
                    "gh",
                    &[
                        "pr",
                        "view",
                        &num_s,
                        "--repo",
                        repo,
                        "--json",
                        "number,title,body,author,baseRefName,headRefName,headRefOid,isDraft,files,labels,url",
                    ],
                    &scope.canonical_root,
                    DEFAULT_MAX_CMD_OUTPUT_BYTES,
                )?,
                "pr_diff" => run_bounded_cmd(
                    "gh",
                    &["pr", "diff", &num_s, "--repo", repo],
                    &scope.canonical_root,
                    DEFAULT_MAX_CMD_OUTPUT_BYTES,
                )?,
                _ => run_bounded_cmd(
                    "gh",
                    &["pr", "view", &num_s, "--repo", repo, "--json", "comments,reviews"],
                    &scope.canonical_root,
                    DEFAULT_MAX_CMD_OUTPUT_BYTES,
                )?,
            };
            Ok(json!({ "output": output }))
        }
        other => Err(WorkspaceToolError::InvalidArg(format!(
            "Unknown built-in tool '{other}'"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fs_workspace_reads_lists_greps_and_blocks_path_escapes() {
        let base = std::env::temp_dir().join(format!(
            "eliv-ws-tool-{}",
            ulid::Ulid::new().to_string().to_lowercase()
        ));
        let ws = base.join("workspace");
        let outside = base.join("outside.txt");
        fs::create_dir_all(ws.join("src")).unwrap();
        fs::create_dir_all(ws.join("node_modules/pkg")).unwrap();
        fs::write(&outside, "secret outside content").unwrap();
        fs::write(ws.join("src/main.rs"), "fn main() {\n    println!(\"hello\");\n}\n").unwrap();
        fs::write(ws.join("node_modules/pkg/index.js"), "ignored").unwrap();

        let scope = WorkspaceToolScope::new(&ws).unwrap();

        // Read bounded line range
        let read = fs_read_file(&scope, "src/main.rs", Some(2), Some(2)).unwrap();
        assert_eq!(read.content.trim(), "println!(\"hello\");");
        assert_eq!(read.total_lines, 3);

        // List skips node_modules and filters by glob
        let listed = fs_list_files(&scope, Some("src/**"), None).unwrap();
        assert_eq!(listed.files, vec!["src/main.rs"]);
        let listed_all = fs_list_files(&scope, None, None).unwrap();
        assert!(!listed_all.files.iter().any(|f| f.contains("node_modules")));

        // Grep finds literal match
        let grep = fs_grep(&scope, "println!", Some("src/**"), None).unwrap();
        assert_eq!(grep.matches.len(), 1);
        assert_eq!(grep.matches[0].line, 2);

        // Path traversal escape rejected!
        let esc_rel = scope.resolve_read_path("../outside.txt");
        assert!(matches!(esc_rel, Err(WorkspaceToolError::PathEscape(_))));
        let esc_abs = scope.resolve_read_path(&outside.to_string_lossy());
        assert!(matches!(esc_abs, Err(WorkspaceToolError::PathEscape(_))));

        // Git option-injection rejected!
        assert!(validate_git_ref("--upload-pack=evil").is_err());

        let _ = fs::remove_dir_all(&base);
    }
}
