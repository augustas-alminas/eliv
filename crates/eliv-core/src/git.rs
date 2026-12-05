use crate::config::normalize_path;
use crate::git_base;
use crate::git_refs::{self, Head};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Files a report lists for display (`cap_files`); totals always count every file.
const MAX_CHANGED_FILES: usize = 300;
/// Files a probe keeps at most; past that only the totals grow (a wrong base can list a whole repo).
const MAX_PROBED_FILES: usize = 20_000;
const MAX_DIFF_BYTES: usize = 256 * 1024;
const MAX_UNTRACKED_COUNT_BYTES: u64 = 512 * 1024;
/// Bytes of untracked files read at most per probe to count their lines.
const UNTRACKED_COUNT_BUDGET: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DiffMode {
    #[default]
    Working,
    Branch,
}

impl DiffMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Branch => "branch",
        }
    }

    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
            Some("branch") => Self::Branch,
            _ => Self::Working,
        }
    }

    pub fn parse_strict(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "working" => Some(Self::Working),
            "branch" => Some(Self::Branch),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct GitSnapshot {
    pub branch: Option<String>,
    pub dirty_files: Option<i64>,
    pub insertions: Option<i64>,
    pub deletions: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitChangedFile {
    pub path: String,
    pub rel_path: String,
    pub status: String,
    pub staged: bool,
    pub unstaged: bool,
    pub insertions: Option<i64>,
    pub deletions: Option<i64>,
    #[serde(default)]
    pub touched_by_session: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GitChangesReport {
    pub repo_root: Option<String>,
    #[serde(default)]
    pub label: String,
    pub branch: Option<String>,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub base_ref: Option<String>,
    pub files: Vec<GitChangedFile>,
    pub total_insertions: i64,
    pub total_deletions: i64,
    pub truncated: bool,
    /// In a wrapper workspace: the task a linked worktree belongs to (the folder holding it).
    #[serde(default)]
    pub task: Option<String>,
    /// In a wrapper workspace: `own` (a task checkout) or `shared` (narrowed to the session's files).
    #[serde(default)]
    pub scope: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitFileDiff {
    #[serde(default)]
    pub repo_root: String,
    pub rel_path: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub base_ref: Option<String>,
    pub diff: String,
    pub truncated: bool,
    pub binary: bool,
}

/// Pure filesystem walk upward checking for `.git` (directory or linked-worktree file).
/// Zero subprocesses — safe to call on every mutating file hook.
pub fn find_git_root_fast(path: &Path) -> Option<String> {
    let mut cur = if path.is_dir() {
        Some(path)
    } else {
        path.parent()
    };
    while let Some(dir) = cur {
        if dir.join(".git").exists() {
            return Some(normalize_path(dir));
        }
        cur = dir.parent();
    }
    None
}

/// Case-normalized forward-slash key used for matching file/repo paths across OS conventions.
pub fn path_norm_key(path: &str) -> String {
    let slashes = path.replace('\\', "/");
    let trimmed = slashes.trim_end_matches('/');
    #[cfg(windows)]
    {
        trimmed.to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        trimmed.to_string()
    }
}

/// Builds a concise label for a git repo relative to `project_root` when nested inside it.
pub fn format_repo_label(repo_root: &str, project_root: Option<&str>) -> String {
    if let Some(proj) = project_root {
        let r_key = path_norm_key(repo_root);
        let p_key = path_norm_key(proj);
        if r_key == p_key {
            return Path::new(repo_root)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| repo_root.to_string());
        }
        if r_key.starts_with(&p_key) && r_key.as_bytes().get(p_key.len()) == Some(&b'/') {
            let norm_slashes = repo_root.replace('\\', "/");
            if let Some(rel) = norm_slashes.get(p_key.len() + 1..) {
                let clean = rel.trim_end_matches('/');
                if !clean.is_empty() {
                    return clean.to_string();
                }
            }
        }
    }
    Path::new(repo_root)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| repo_root.to_string())
}

pub(crate) fn git_cmd(cwd: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.args(["--no-optional-locks", "-c", "core.quotepath=false"]);
    cmd.current_dir(cwd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Runs two git commands at the same time (each costs mostly process start-up) and returns each one's stdout when it
/// succeeded.
fn run_pair(a: &mut Command, b: &mut Command) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    let spawn = |cmd: &mut Command| {
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()
    };
    let (first, second) = (spawn(a), spawn(b));
    let finish = |child: Option<std::process::Child>| {
        child
            .and_then(|c| c.wait_with_output().ok())
            .filter(|o| o.status.success())
            .map(|o| o.stdout)
    };
    (finish(first), finish(second))
}

/// The repo holding `cwd` (a pure filesystem walk); `None` outside a repo.
fn repo_root_of(cwd: &Path) -> Option<PathBuf> {
    if !cwd.is_dir() {
        return None;
    }
    find_git_root_fast(cwd).map(PathBuf::from)
}

/// The checked-out branch, or `@<short id>` when detached: read from files, asking git only when they cannot answer.
fn branch_label(repo_root: &Path) -> Option<String> {
    match git_refs::read_head(repo_root) {
        Some(Head::Branch { name, .. }) => Some(name),
        Some(Head::Detached { sha }) => Some(format!("@{}", &sha[..7])),
        None => probe_branch(repo_root),
    }
}

fn probe_branch(cwd: &Path) -> Option<String> {
    let branch_out = git_cmd(cwd)
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let branch_raw = String::from_utf8_lossy(&branch_out.stdout)
        .trim()
        .to_string();
    if branch_raw.is_empty() {
        None
    } else if branch_raw == "HEAD" {
        git_cmd(cwd)
            .args(["rev-parse", "--short", "HEAD"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| format!("@{}", String::from_utf8_lossy(&o.stdout).trim()))
    } else {
        Some(branch_raw)
    }
}

/// Probes current git branch and working-tree diff summary. Returns empty fields outside git repos.
pub fn probe_git(cwd: &Path) -> GitSnapshot {
    let Some(root) = repo_root_of(cwd) else {
        return GitSnapshot::default();
    };
    let Some(branch) = branch_label(&root) else {
        return GitSnapshot::default();
    };
    let (status, numstat) = run_pair(
        git_cmd(cwd).args(["status", "--porcelain", "--untracked-files=normal"]),
        git_cmd(cwd).args(["diff", "--numstat", "HEAD"]),
    );
    let dirty_files = status.map(|out| {
        String::from_utf8_lossy(&out)
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count() as i64
    });
    let (insertions, deletions) = numstat
        .map(|out| parse_numstat(&String::from_utf8_lossy(&out)))
        .unwrap_or((None, None));

    GitSnapshot {
        branch: Some(branch),
        dirty_files,
        insertions,
        deletions,
    }
}

/// Lists current git working-tree changes in `cwd` (backwards-compatible single-repo helper).
pub fn probe_git_changes(cwd: &Path) -> GitChangesReport {
    let label = format_repo_label(&normalize_path(cwd), None);
    let mut report = probe_repo_changes(cwd, label, DiffMode::Working, &[], None);
    cap_files(&mut report);
    report
}

/// Every change in the repo holding `cwd`: against `HEAD` (Working), or against the branch's fork point from its base
/// (Branch, see `git_base`; Working when no base exists). Session-independent, uncapped and unannotated, so one probe
/// serves every session and surface; `mark_touched` and `cap_files` finish it for display. Totals count every file.
pub fn probe_repo_changes(
    cwd: &Path,
    label: String,
    mode: DiffMode,
    bases: &[String],
    pr_base: Option<&str>,
) -> GitChangesReport {
    let Some(root) = repo_root_of(cwd) else {
        return GitChangesReport {
            label,
            mode: mode.as_str().to_string(),
            ..GitChangesReport::default()
        };
    };
    let branch = branch_label(&root);
    let mut report = GitChangesReport {
        repo_root: Some(normalize_path(&root)),
        label,
        mode: DiffMode::Working.as_str().to_string(),
        ..GitChangesReport::default()
    };
    if mode == DiffMode::Branch {
        let current = branch.as_deref().filter(|b| !b.starts_with('@'));
        if let Some(choice) = git_base::resolve_branch_base(&root, current, bases, pr_base) {
            report.branch = branch;
            report.mode = DiffMode::Branch.as_str().to_string();
            report.base_ref = Some(choice.base_ref);
            fill_branch_changes(&root, &choice.fork_sha, &mut report);
            return report;
        }
    }
    report.branch = branch;
    fill_working_changes(&root, &mut report);
    report
}

/// Marks the files `touched` (normalized path keys) holds as written by the session.
pub fn mark_touched(report: &mut GitChangesReport, touched: &HashSet<String>) {
    for file in &mut report.files {
        file.touched_by_session = touched.contains(&path_norm_key(&file.path));
    }
}

/// Trims the file list for display; the totals keep counting every file.
pub fn cap_files(report: &mut GitChangesReport) {
    if report.files.len() > MAX_CHANGED_FILES {
        report.files.truncate(MAX_CHANGED_FILES);
        report.truncated = true;
    }
}

/// One changed file before it becomes a `GitChangedFile`.
struct DiffEntry {
    rel_path: String,
    status: String,
    staged: bool,
    unstaged: bool,
    insertions: Option<i64>,
    deletions: Option<i64>,
}

/// Working mode: `status` and `diff --numstat HEAD`, run side by side.
fn fill_working_changes(root: &Path, report: &mut GitChangesReport) {
    let (status, numstat) = run_pair(
        git_cmd(root).args(["status", "--porcelain=v1", "--untracked-files=normal", "-z"]),
        git_cmd(root).args(["diff", "--numstat", "-z", "HEAD"]),
    );
    // A repo without commits has no `HEAD` to diff against.
    let numstat = numstat.or_else(|| {
        git_cmd(root)
            .args(["diff", "--numstat", "-z"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| o.stdout)
    });
    let mut stats = HashMap::new();
    parse_numstat_z(&numstat.unwrap_or_default(), &mut stats);
    let entries = parse_porcelain_z(&status.unwrap_or_default())
        .into_iter()
        .map(|entry| {
            let (insertions, deletions) = stats.get(&entry.rel_path).copied().unwrap_or((None, None));
            DiffEntry {
                rel_path: entry.rel_path,
                status: entry.status,
                staged: entry.staged,
                unstaged: entry.unstaged,
                insertions,
                deletions,
            }
        });
    fill_files(root, entries, report);
}

/// Branch mode: one `diff --raw --numstat` pass from the fork point to the working tree (committed and uncommitted
/// work), plus untracked files, run side by side.
fn fill_branch_changes(root: &Path, fork_sha: &str, report: &mut GitChangesReport) {
    let (diff, untracked) = run_pair(
        git_cmd(root).args(["diff", "--raw", "--numstat", "-M", "-z", fork_sha]),
        git_cmd(root).args(["ls-files", "--others", "--exclude-standard", "-z"]),
    );
    let mut entries = parse_raw_numstat_z(&diff.unwrap_or_default());
    let mut seen: HashSet<String> = entries.iter().map(|e| e.rel_path.clone()).collect();
    for raw in untracked.unwrap_or_default().split(|&b| b == 0) {
        let rel = String::from_utf8_lossy(raw).replace('\\', "/");
        if !rel.is_empty() && seen.insert(rel.clone()) {
            entries.push(DiffEntry {
                rel_path: rel,
                status: "?".to_string(),
                staged: false,
                unstaged: false,
                insertions: None,
                deletions: None,
            });
        }
    }
    fill_files(root, entries.into_iter(), report);
}

/// Turns entries into the report's files (at most `MAX_PROBED_FILES`) and totals (every file), counting untracked
/// files' lines within `UNTRACKED_COUNT_BUDGET`.
fn fill_files(root: &Path, entries: impl Iterator<Item = DiffEntry>, report: &mut GitChangesReport) {
    let mut budget = UNTRACKED_COUNT_BUDGET;
    for mut entry in entries {
        if entry.status == "?" && entry.insertions.is_none() {
            entry.insertions = count_untracked_lines(&root.join(&entry.rel_path), &mut budget);
        }
        report.total_insertions += entry.insertions.unwrap_or(0);
        report.total_deletions += entry.deletions.unwrap_or(0);
        if report.files.len() >= MAX_PROBED_FILES {
            report.truncated = true;
            continue;
        }
        report.files.push(GitChangedFile {
            path: normalize_path(&root.join(&entry.rel_path)),
            rel_path: entry.rel_path,
            status: entry.status,
            staged: entry.staged,
            unstaged: entry.unstaged,
            insertions: entry.insertions,
            deletions: entry.deletions,
            touched_by_session: false,
        });
    }
}

/// Parses `diff --raw --numstat -z`: every raw record (`:<modes> <ids> <status>\0<path>\0`, two paths for a rename or
/// copy) comes first, then every numstat record in the same order.
fn parse_raw_numstat_z(bytes: &[u8]) -> Vec<DiffEntry> {
    let mut tokens = bytes.split(|&b| b == 0).peekable();
    let mut entries = Vec::new();
    while let Some(header) = tokens.next_if(|t| t.first() == Some(&b':')) {
        let header = String::from_utf8_lossy(header);
        let status = header
            .rsplit(' ')
            .next()
            .and_then(|s| s.chars().next())
            .unwrap_or('M');
        if matches!(status, 'R' | 'C') {
            let _old = tokens.next();
        }
        let Some(path) = tokens.next() else { break };
        entries.push(DiffEntry {
            rel_path: String::from_utf8_lossy(path).replace('\\', "/"),
            status: status.to_string(),
            staged: false,
            unstaged: false,
            insertions: None,
            deletions: None,
        });
    }
    let mut stats = HashMap::new();
    parse_numstat_tokens(tokens, &mut stats);
    for entry in &mut entries {
        if let Some((insertions, deletions)) = stats.get(&entry.rel_path) {
            entry.insertions = *insertions;
            entry.deletions = *deletions;
        }
    }
    entries
}

/// Reads an on-demand unified diff for a single repo-relative path (backwards-compatible helper).
pub fn probe_git_file_diff(cwd: &Path, rel_path: &str) -> Option<GitFileDiff> {
    probe_git_file_diff_in_repo(cwd, rel_path, DiffMode::Working, None, &[])
}

/// Reads an on-demand unified diff for a single repo-relative path, capped at 256 KiB.
pub fn probe_git_file_diff_in_repo(
    cwd: &Path,
    rel_path: &str,
    mode: DiffMode,
    explicit_base: Option<&str>,
    candidate_bases: &[String],
) -> Option<GitFileDiff> {
    if !cwd.is_dir() || rel_path.trim().is_empty() {
        return None;
    }
    let clean_rel = rel_path.trim().replace('\\', "/");
    if clean_rel.starts_with('/')
        || clean_rel.starts_with('-')
        || clean_rel.split('/').any(|s| s == "..")
    {
        return None;
    }

    let repo_root = repo_root_of(cwd)?;
    let repo_root_norm = normalize_path(&repo_root);

    let mut effective_mode = mode;
    let mut used_base: Option<String> = None;
    let mut rev_arg: Option<String> = None;

    if mode == DiffMode::Branch {
        if let Some(base) = explicit_base.map(str::trim).filter(|s| !s.is_empty() && !s.starts_with('-'))
            && let Some(fork_out) = git_cmd(&repo_root)
                .args(["merge-base", base, "HEAD"])
                .output()
                .ok()
                .filter(|o| o.status.success())
        {
            let sha = String::from_utf8_lossy(&fork_out.stdout).trim().to_string();
            if !sha.is_empty() {
                used_base = Some(base.to_string());
                rev_arg = Some(sha);
            }
        }
        if rev_arg.is_none() {
            let branch = branch_label(&repo_root);
            let current = branch.as_deref().filter(|b| !b.starts_with('@'));
            if let Some(choice) = git_base::resolve_branch_base(&repo_root, current, candidate_bases, None) {
                used_base = Some(choice.base_ref);
                rev_arg = Some(choice.fork_sha);
            } else {
                effective_mode = DiffMode::Working;
            }
        }
    }

    let diff_out = if let Some(ref rev) = rev_arg {
        git_cmd(&repo_root)
            .args(["diff", "--no-color", rev, "--", &clean_rel])
            .output()
            .ok()
            .filter(|o| o.status.success())
    } else {
        git_cmd(&repo_root)
            .args(["diff", "--no-color", "HEAD", "--", &clean_rel])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .or_else(|| {
                git_cmd(&repo_root)
                    .args(["diff", "--no-color", "--", &clean_rel])
                    .output()
                    .ok()
                    .filter(|o| o.status.success())
            })
    };

    let mut raw = diff_out
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();

    // Untracked new file: synthesize an added-file diff when file is small text.
    if raw.trim().is_empty() {
        let abs = repo_root.join(&clean_rel);
        if abs.is_file()
            && let Ok(bytes) = std::fs::read(&abs)
        {
            if bytes.iter().take(8000).any(|&b| b == 0) {
                return Some(GitFileDiff {
                    repo_root: repo_root_norm,
                    rel_path: clean_rel,
                    mode: effective_mode.as_str().to_string(),
                    base_ref: used_base,
                    diff: String::new(),
                    truncated: false,
                    binary: true,
                });
            }
            let text = String::from_utf8_lossy(&bytes);
            let mut out = format!("--- /dev/null\n+++ b/{clean_rel}\n");
            let line_count = text.lines().count();
            out.push_str(&format!("@@ -0,0 +1,{line_count} @@\n"));
            for line in text.lines() {
                if out.len() > MAX_DIFF_BYTES {
                    break;
                }
                out.push('+');
                out.push_str(line);
                out.push('\n');
            }
            raw = out;
        }
    }

    let binary = raw.contains("Binary files ") && raw.contains(" differ");
    let (diff, truncated) = truncate_utf8(&raw, MAX_DIFF_BYTES);
    Some(GitFileDiff {
        repo_root: repo_root_norm,
        rel_path: clean_rel,
        mode: effective_mode.as_str().to_string(),
        base_ref: used_base,
        diff,
        truncated,
        binary,
    })
}

/// Lines of an untracked text file, read only when it fits both the per-file cap and what is left of `budget`.
fn count_untracked_lines(path: &Path, budget: &mut u64) -> Option<i64> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_UNTRACKED_COUNT_BYTES || meta.len() > *budget {
        return None;
    }
    *budget -= meta.len();
    let bytes = std::fs::read(path).ok()?;
    if bytes.iter().take(8000).any(|&b| b == 0) {
        return None;
    }
    let count = bytes.iter().filter(|&&b| b == b'\n').count()
        + usize::from(!bytes.is_empty() && bytes.last() != Some(&b'\n'));
    Some(count as i64)
}

fn truncate_utf8(input: &str, max_bytes: usize) -> (String, bool) {
    if input.len() <= max_bytes {
        return (input.to_string(), false);
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    (input[..end].to_string(), true)
}

struct PorcelainEntry {
    rel_path: String,
    status: String,
    staged: bool,
    unstaged: bool,
}

fn parse_porcelain_z(bytes: &[u8]) -> Vec<PorcelainEntry> {
    let mut out = Vec::new();
    let mut parts = bytes.split(|&b| b == 0).peekable();
    while let Some(chunk) = parts.next() {
        if chunk.len() < 4 || chunk[2] != b' ' {
            continue;
        }
        let x = chunk[0] as char;
        let y = chunk[1] as char;
        let rel_path = String::from_utf8_lossy(&chunk[3..])
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_string();
        if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') {
            let _ = parts.next();
        }
        if rel_path.is_empty() {
            continue;
        }
        let (status, staged, unstaged) = if x == '?' && y == '?' {
            ("?".to_string(), false, true)
        } else {
            let staged = x != ' ' && x != '?';
            let unstaged = y != ' ';
            let code = if y != ' ' { y } else { x };
            (code.to_string(), staged, unstaged)
        };
        out.push(PorcelainEntry {
            rel_path,
            status,
            staged,
            unstaged,
        });
    }
    out
}

fn parse_numstat(output: &str) -> (Option<i64>, Option<i64>) {
    let mut ins = 0i64;
    let mut del = 0i64;
    for line in output.lines() {
        let mut parts = line.split('\t');
        let Some(a) = parts.next() else { continue };
        let Some(b) = parts.next() else { continue };
        if let Ok(n) = a.parse::<i64>() {
            ins += n;
        }
        if let Ok(n) = b.parse::<i64>() {
            del += n;
        }
    }
    (Some(ins), Some(del))
}

type NumstatMap = HashMap<String, (Option<i64>, Option<i64>)>;

fn parse_numstat_z(bytes: &[u8], out: &mut NumstatMap) {
    parse_numstat_tokens(bytes.split(|&b| b == 0), out);
}

/// Numstat records from NUL-separated tokens: `<ins>\t<del>\t<path>`, or `<ins>\t<del>\t` then the old and new path of
/// a rename. Binary files count as `-` (`None`).
fn parse_numstat_tokens<'a>(mut parts: impl Iterator<Item = &'a [u8]>, out: &mut NumstatMap) {
    while let Some(chunk) = parts.next() {
        if chunk.is_empty() {
            continue;
        }
        let text = String::from_utf8_lossy(chunk);
        let mut cols = text.splitn(3, '\t');
        let Some(a) = cols.next() else { continue };
        let Some(b) = cols.next() else { continue };
        let Some(rest) = cols.next() else { continue };
        let ins = a.parse::<i64>().ok();
        let del = b.parse::<i64>().ok();
        let path = if rest.is_empty() {
            let _old = parts.next();
            let Some(new_p) = parts.next() else { continue };
            String::from_utf8_lossy(new_p).replace('\\', "/")
        } else {
            rest.replace('\\', "/")
        };
        if !path.is_empty() {
            out.insert(path, (ins, del));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_git_numstat() {
        let sample = "12\t3\tsrc/main.rs\n-\t-\tassets/logo.png\n4\t1\tREADME.md\n";
        assert_eq!(parse_numstat(sample), (Some(16), Some(4)));
    }

    #[test]
    fn parses_porcelain_numstat_and_name_status_z() {
        let porcelain = b" M src/app.ts\0?? docs/note.md\0R  new/a.rs\0old/a.rs\0";
        let entries = parse_porcelain_z(porcelain);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].rel_path, "src/app.ts");
        assert_eq!(entries[0].status, "M");
        assert!(!entries[0].staged && entries[0].unstaged);
        assert_eq!(entries[1].rel_path, "docs/note.md");
        assert_eq!(entries[1].status, "?");
        assert_eq!(entries[2].rel_path, "new/a.rs");
        assert_eq!(entries[2].status, "R");
        assert!(entries[2].staged);

        let numstat = b"10\t2\tsrc/app.ts\x005\t0\t\0old/a.rs\0new/a.rs\0-\t-\timg.png\0";
        let mut map = HashMap::new();
        parse_numstat_z(numstat, &mut map);
        assert_eq!(map.get("src/app.ts"), Some(&(Some(10), Some(2))));
        assert_eq!(map.get("new/a.rs"), Some(&(Some(5), Some(0))));
        assert_eq!(map.get("img.png"), Some(&(None, None)));

        // `diff --raw --numstat -z` as git 2.52 prints it: raw records first, then numstat in the same order.
        let combined = b":000000 100644 0000000 76d4bb8 A\0added.txt\0:000000 100644 0000000 bdc955b A\0bin.dat\0\
:100644 000000 286c5f5 0000000 D\0del.txt\0:100644 100644 0fdf397 f9d9a01 R085\0old.txt\0new.txt\0\
1\t0\tadded.txt\0-\t-\tbin.dat\0\x30\t1\tdel.txt\x001\t0\t\0old.txt\0new.txt\0";
        let entries = parse_raw_numstat_z(combined);
        let got: Vec<(&str, &str, Option<i64>, Option<i64>)> = entries
            .iter()
            .map(|e| (e.rel_path.as_str(), e.status.as_str(), e.insertions, e.deletions))
            .collect();
        assert_eq!(
            got,
            vec![
                ("added.txt", "A", Some(1), Some(0)),
                ("bin.dat", "A", None, None),
                ("del.txt", "D", Some(0), Some(1)),
                ("new.txt", "R", Some(1), Some(0)),
            ]
        );
    }

    #[test]
    fn totals_count_every_file_while_the_list_is_capped_for_display() {
        let dir = std::env::temp_dir().join(format!("eliv-totals-{}", ulid::Ulid::new()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let run = |args: &[&str]| {
            let out = git_cmd(&dir)
                .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"])
                .args(args)
                .output()
                .expect("git");
            assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        };
        run(&["init", "-q", "-b", "master"]);
        run(&["commit", "-q", "--allow-empty", "-m", "root"]);
        let count = MAX_CHANGED_FILES + 20;
        for i in 0..count {
            std::fs::write(dir.join(format!("f{i:03}.txt")), "a\nb\n").expect("write");
        }
        run(&["add", "."]);

        let mut report = probe_repo_changes(&dir, "repo".to_string(), DiffMode::Working, &[], None);
        assert_eq!(report.files.len(), count);
        assert_eq!(report.total_insertions, 2 * count as i64);
        assert!(!report.truncated);
        cap_files(&mut report);
        assert_eq!(report.files.len(), MAX_CHANGED_FILES);
        assert_eq!(report.total_insertions, 2 * count as i64);
        assert!(report.truncated);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_nested_worktree_git_root_without_walking_to_wrapper() {
        let base = std::env::temp_dir().join(format!("eliv-gitroot-{}", ulid::Ulid::new()));
        let wrapper_git = base.join(".git");
        let worktree = base.join("worktrees").join("retry").join("engine");
        let nested_file = worktree.join("src").join("index.ts");
        std::fs::create_dir_all(&wrapper_git).expect("wrapper git");
        std::fs::create_dir_all(nested_file.parent().unwrap()).expect("src");
        // Linked worktrees have a `.git` file, not a directory.
        std::fs::write(worktree.join(".git"), "gitdir: ../../repos/engine/.git/worktrees/engine-wt1")
            .expect("git file");
        std::fs::write(&nested_file, "export const x = 1;\n").expect("file");

        let found = find_git_root_fast(&nested_file).expect("found root");
        assert_eq!(path_norm_key(&found), path_norm_key(&normalize_path(&worktree)));
        assert_eq!(
            format_repo_label(&found, Some(&normalize_path(&base))),
            "worktrees/retry/engine"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn branch_mode_picks_nearest_base_and_includes_committed_and_uncommitted() {
        let dir = std::env::temp_dir().join(format!("eliv-branch-diff-{}", ulid::Ulid::new()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let run = |args: &[&str]| {
            let out = git_cmd(&dir)
                .args(args)
                .env("GIT_AUTHOR_NAME", "Test")
                .env("GIT_AUTHOR_EMAIL", "test@example.com")
                .env("GIT_COMMITTER_NAME", "Test")
                .env("GIT_COMMITTER_EMAIL", "test@example.com")
                .output()
                .expect("git");
            assert!(
                out.status.success(),
                "git {:?} failed: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
        };

        run(&["init", "-b", "master"]);
        std::fs::write(dir.join("base.txt"), "root\n").expect("write");
        run(&["add", "."]);
        run(&["commit", "-m", "root"]);

        // Advance master by 2 commits, then create a staging base branch with 3 commits.
        std::fs::write(dir.join("master1.txt"), "m1\n").expect("m1");
        run(&["add", "."]);
        run(&["commit", "-m", "m1"]);
        run(&["branch", "staging"]);

        run(&["checkout", "staging"]);
        for i in 1..=3 {
            std::fs::write(dir.join(format!("staging-{i}.txt")), format!("c{i}\n")).expect("c");
            run(&["add", "."]);
            run(&["commit", "-m", &format!("c{i}")]);
        }

        // Feature branch cut from staging with 1 committed change + 1 uncommitted change.
        run(&["checkout", "-b", "feat/sample"]);
        std::fs::write(dir.join("committed.ts"), "export const a = 1;\n").expect("committed");
        run(&["add", "."]);
        run(&["commit", "-m", "feat: add committed"]);
        std::fs::write(dir.join("wip.ts"), "export const b = 2;\n").expect("wip");

        let bases = vec!["staging".to_string(), "master".to_string()];
        let mut touched = HashSet::new();
        touched.insert(path_norm_key(&normalize_path(&dir.join("wip.ts"))));

        let mut working = probe_repo_changes(&dir, "repo".to_string(), DiffMode::Working, &bases, None);
        mark_touched(&mut working, &touched);
        assert_eq!(working.mode, "working");
        assert_eq!(working.files.len(), 1);
        assert_eq!(working.files[0].rel_path, "wip.ts");
        assert!(working.files[0].touched_by_session);

        let branch = probe_repo_changes(&dir, "repo".to_string(), DiffMode::Branch, &bases, None);
        assert_eq!(branch.mode, "branch");
        assert_eq!(branch.branch.as_deref(), Some("feat/sample"));
        assert_eq!((branch.total_insertions, branch.total_deletions), (2, 0));
        assert_eq!(branch.base_ref.as_deref(), Some("staging"));
        let names: Vec<&str> = branch.files.iter().map(|f| f.rel_path.as_str()).collect();
        assert!(names.contains(&"committed.ts"), "expected committed.ts in {names:?}");
        assert!(names.contains(&"wip.ts"), "expected wip.ts in {names:?}");
        assert!(!names.contains(&"staging-1.txt"), "must not include staging base files: {names:?}");

        let diff = probe_git_file_diff_in_repo(&dir, "committed.ts", DiffMode::Branch, Some("staging"), &bases)
            .expect("branch diff");
        assert!(diff.diff.contains("+export const a = 1;"));
        assert_eq!(diff.base_ref.as_deref(), Some("staging"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
