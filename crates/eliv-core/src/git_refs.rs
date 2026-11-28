//! Reads a checkout's refs from its files instead of starting git: `HEAD`, loose refs and `packed-refs`. Because
//! spawning git processes is expensive on Windows in large repos, everything that only depends on ref values is read here.
//! Answers `None` where the files cannot (a reftable repo, an unreadable file); callers then ask git.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

/// What `HEAD` points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Head {
    /// On a branch; `sha` is `None` before its first commit.
    Branch {
        name: String,
        sha: Option<String>,
    },
    Detached {
        sha: String,
    },
}

impl Head {
    pub fn sha(&self) -> Option<&str> {
        match self {
            Self::Branch { sha, .. } => sha.as_deref(),
            Self::Detached { sha } => Some(sha),
        }
    }

    pub fn branch(&self) -> Option<&str> {
        match self {
            Self::Branch { name, .. } => Some(name),
            Self::Detached { .. } => None,
        }
    }
}

/// A checkout's git dir and common dir: its `.git` folder, or a linked worktree's admin folder and the main repo's
/// `.git` it points back to.
pub fn git_dirs(repo_root: &Path) -> Option<(PathBuf, PathBuf)> {
    let dot = repo_root.join(".git");
    if dot.is_dir() {
        return Some((dot.clone(), dot));
    }
    let text = std::fs::read_to_string(&dot).ok()?;
    let raw = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("gitdir:"))?
        .trim();
    let admin = absolute_from(repo_root, raw);
    let common = std::fs::read_to_string(admin.join("commondir"))
        .map(|c| absolute_from(&admin, c.trim()))
        .unwrap_or_else(|_| admin.clone());
    Some((admin, common))
}

pub(crate) fn absolute_from(base: &Path, raw: &str) -> PathBuf {
    let path = Path::new(raw);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

/// Whether refs live in files ELIV can read (`false` for a reftable repo).
pub fn refs_readable(common: &Path) -> bool {
    !common.join("reftable").is_dir()
}

/// The checkout's `HEAD`, read from its files; `None` when they cannot answer.
pub fn read_head(repo_root: &Path) -> Option<Head> {
    let (git_dir, common) = git_dirs(repo_root)?;
    if !refs_readable(&common) {
        return None;
    }
    let raw = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let raw = raw.trim();
    if let Some(target) = raw.strip_prefix("ref:").map(str::trim) {
        let name = target.strip_prefix("refs/heads/")?.to_string();
        let sha = resolve_ref(&common, target);
        return Some(Head::Branch { name, sha });
    }
    is_sha(raw).then(|| Head::Detached {
        sha: raw.to_string(),
    })
}

/// A full ref name (`refs/remotes/origin/release`) to its commit ID, following symbolic refs; `None` when it does not
/// exist (or the repo keeps refs in a reftable, see `refs_readable`).
pub fn resolve_ref(common: &Path, full_ref: &str) -> Option<String> {
    let mut name = full_ref.to_string();
    for _ in 0..4 {
        match std::fs::read_to_string(common.join(&name)) {
            Ok(text) => {
                let text = text.trim();
                if let Some(next) = text.strip_prefix("ref:") {
                    name = next.trim().to_string();
                    continue;
                }
                return is_sha(text).then(|| text.to_string());
            }
            Err(_) => return packed_refs(common)?.get(&name).cloned(),
        }
    }
    None
}

/// The target of a symbolic ref, one level (`refs/remotes/origin/HEAD` → `refs/remotes/origin/master`).
pub fn symbolic_target(common: &Path, full_ref: &str) -> Option<String> {
    let text = std::fs::read_to_string(common.join(full_ref)).ok()?;
    text.trim()
        .strip_prefix("ref:")
        .map(|target| target.trim().to_string())
}

fn is_sha(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

type PackedRefs = Arc<HashMap<String, String>>;
/// Per common dir: the `packed-refs` modified time and size it was parsed at, and its refs.
type PackedRefsCache = Mutex<HashMap<PathBuf, (SystemTime, u64, PackedRefs)>>;

/// `packed-refs` of each common dir, parsed once per change of its modified time and size.
fn packed_refs(common: &Path) -> Option<PackedRefs> {
    static CACHE: OnceLock<PackedRefsCache> = OnceLock::new();
    let path = common.join("packed-refs");
    let meta = std::fs::metadata(&path).ok()?;
    let stamp = (meta.modified().ok()?, meta.len());
    let cache = CACHE.get_or_init(Mutex::default);
    if let Some((modified, len, refs)) =
        cache.lock().expect("packed refs mutex poisoned").get(&path)
        && (*modified, *len) == stamp
    {
        return Some(Arc::clone(refs));
    }
    let text = std::fs::read_to_string(&path).ok()?;
    let refs: PackedRefs = Arc::new(parse_packed_refs(&text));
    cache
        .lock()
        .expect("packed refs mutex poisoned")
        .insert(path, (stamp.0, stamp.1, Arc::clone(&refs)));
    Some(refs)
}

fn parse_packed_refs(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter(|line| !line.starts_with('#') && !line.starts_with('^'))
        .filter_map(|line| line.split_once(' '))
        .filter(|(sha, _)| is_sha(sha))
        .map(|(sha, name)| (name.trim().to_string(), sha.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) -> String {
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
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    #[test]
    fn parses_packed_refs_and_skips_peeled_lines() {
        let sha = "a".repeat(40);
        let text = format!(
            "# pack-refs with: peeled\n{sha} refs/remotes/origin/staging\n^{sha}\nzz refs/bad\n"
        );
        let refs = parse_packed_refs(&text);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs.get("refs/remotes/origin/staging"), Some(&sha));
    }

    #[test]
    fn reads_head_loose_and_packed_refs_like_git_does() {
        let root = std::env::temp_dir().join(format!("eliv-refs-{}", ulid::Ulid::new()));
        let main = root.join("main");
        std::fs::create_dir_all(&main).unwrap();
        git(&main, &["init", "-q", "-b", "master"]);
        git(&main, &["commit", "-q", "--allow-empty", "-m", "root"]);
        git(&main, &["branch", "staging"]);
        git(&main, &["update-ref", "refs/remotes/origin/master", "HEAD"]);
        git(
            &main,
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/master",
            ],
        );
        git(&main, &["pack-refs", "--all"]);
        let wt = root.join("wt");
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "feat/task",
                wt.to_str().unwrap(),
            ],
        );
        git(&wt, &["commit", "-q", "--allow-empty", "-m", "task"]);

        let head = read_head(&wt).expect("head");
        assert_eq!(head.branch(), Some("feat/task"));
        assert_eq!(head.sha(), Some(git(&wt, &["rev-parse", "HEAD"]).as_str()));
        let (_, common) = git_dirs(&wt).expect("dirs");
        let packed_master = git(&main, &["rev-parse", "master"]);
        assert_eq!(
            resolve_ref(&common, "refs/heads/staging").as_deref(),
            Some(packed_master.as_str())
        );
        assert_eq!(
            resolve_ref(&common, "refs/remotes/origin/HEAD").as_deref(),
            Some(packed_master.as_str())
        );
        assert_eq!(
            symbolic_target(&common, "refs/remotes/origin/HEAD").as_deref(),
            Some("refs/remotes/origin/master")
        );
        assert_eq!(resolve_ref(&common, "refs/heads/missing"), None);

        git(&wt, &["checkout", "-q", "--detach"]);
        assert_eq!(
            read_head(&wt).and_then(|h| h.branch().map(str::to_string)),
            None
        );
        let _ = std::fs::remove_dir_all(root);
    }
}
