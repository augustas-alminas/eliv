//! Which base a branch is compared against in Branch mode, and where it forked from it.
//!
//! The choice only depends on commit IDs (`HEAD` and each candidate base), which `git_refs` reads from files, so it is
//! cached by them: the git processes run once after a commit, fetch or rebase, and never again until the next one.
//! Candidates and their order are in `candidate_names`; the open pull request's base wins outright, otherwise the base
//! `HEAD` is fewest commits ahead of wins (`docs/workspaces.md`).

use crate::git::{git_cmd, path_norm_key};
use crate::git_refs::{self, git_dirs};
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

/// Fork points remembered at most (one per repo × `HEAD` × set of bases; a few hundred bytes each).
const MAX_CACHED: usize = 1024;
/// Bases tried after the configured ones when nothing better is known.
const FALLBACK_BASES: [&str; 4] = ["origin/main", "origin/master", "main", "master"];

/// The base a branch is compared against, and the commit it forked from it at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseChoice {
    /// Short name as shown (`origin/release`).
    pub base_ref: String,
    pub fork_sha: String,
}

#[derive(Debug, Clone)]
struct Candidate {
    name: String,
    full_ref: String,
    sha: String,
}

/// Picks the base for the checkout at `repo_root` and its fork point. `pr_base` is the base branch of the open pull
/// request whose head is this branch (GitHub's own answer): it wins whenever `origin/<pr_base>` exists locally.
/// Otherwise the base `HEAD` is fewest commits ahead of wins, ties going to the earlier candidate (the repo's default
/// branch first). `None` when no candidate exists.
pub fn resolve_branch_base(
    repo_root: &Path,
    current_branch: Option<&str>,
    configured: &[String],
    pr_base: Option<&str>,
) -> Option<BaseChoice> {
    let (_, common) = git_dirs(repo_root)?;
    let from_files = git_refs::refs_readable(&common);
    let default = from_files
        .then(|| git_refs::symbolic_target(&common, "refs/remotes/origin/HEAD"))
        .flatten()
        .and_then(|target| target.strip_prefix("refs/remotes/").map(str::to_string));
    let names = candidate_names(pr_base, default.as_deref(), configured);
    let (head_sha, candidates) = if from_files {
        let head_sha = git_refs::read_head(repo_root)?.sha()?.to_string();
        let lookup = |full: &str| git_refs::resolve_ref(&common, full);
        (
            head_sha,
            existing_candidates(&names, current_branch, lookup),
        )
    } else {
        resolve_with_git(repo_root, &names, current_branch)?
    };
    if candidates.is_empty() {
        return None;
    }
    let pr_name = pr_base.map(|base| format!("origin/{base}"));
    let key = cache_key(&common, &head_sha, pr_name.as_deref(), &candidates);
    if let Some(hit) = cache().lock().expect("base cache mutex poisoned").get(&key) {
        return Some(hit);
    }
    let chosen = match candidates
        .iter()
        .find(|c| pr_name.as_deref() == Some(c.name.as_str()))
    {
        Some(pr) => pr.clone(),
        None => nearest(repo_root, &head_sha, &candidates)?,
    };
    let fork_sha = merge_base(repo_root, &chosen.sha, &head_sha)?;
    let choice = BaseChoice {
        base_ref: chosen.name,
        fork_sha,
    };
    cache()
        .lock()
        .expect("base cache mutex poisoned")
        .insert(key, choice.clone());
    Some(choice)
}

/// The candidate bases by name, in tie-break order without repeats: the pull request's base, the repo's default
/// branch, the configured bases, then the usual defaults.
fn candidate_names(
    pr_base: Option<&str>,
    default: Option<&str>,
    configured: &[String],
) -> Vec<String> {
    let pr = pr_base.map(|base| format!("origin/{base}"));
    let mut names: Vec<String> = Vec::new();
    let all = pr
        .into_iter()
        .chain(default.map(str::to_string))
        .chain(configured.iter().map(|c| c.trim().to_string()))
        .chain(FALLBACK_BASES.iter().map(|b| (*b).to_string()));
    for name in all {
        if !name.is_empty() && !name.starts_with('-') && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// The full refs a short name may mean: `origin/x` is a remote-tracking branch (or, rarely, a local branch named so),
/// a plain `x` a local branch.
fn full_refs(name: &str) -> Vec<String> {
    if name.contains('/') {
        vec![format!("refs/remotes/{name}"), format!("refs/heads/{name}")]
    } else {
        vec![format!("refs/heads/{name}")]
    }
}

/// The candidates that exist, each at its first existing full ref; a local branch is never its own base.
fn existing_candidates(
    names: &[String],
    current_branch: Option<&str>,
    lookup: impl Fn(&str) -> Option<String>,
) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    for name in names {
        if !name.contains('/') && current_branch == Some(name.as_str()) {
            continue;
        }
        let found = full_refs(name)
            .into_iter()
            .find_map(|full| lookup(&full).map(|sha| (full, sha)));
        if let Some((full_ref, sha)) = found
            && !out.iter().any(|c| c.full_ref == full_ref)
        {
            out.push(Candidate {
                name: name.clone(),
                full_ref,
                sha,
            });
        }
    }
    out
}

/// For a repo whose refs are not in files: `HEAD` and every candidate ref in one `for-each-ref` plus one `rev-parse`.
fn resolve_with_git(
    repo_root: &Path,
    names: &[String],
    current_branch: Option<&str>,
) -> Option<(String, Vec<Candidate>)> {
    let head = git_cmd(repo_root)
        .args(["rev-parse", "--verify", "-q", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let head_sha = String::from_utf8_lossy(&head.stdout).trim().to_string();
    let patterns: Vec<String> = names.iter().flat_map(|n| full_refs(n)).collect();
    let out = git_cmd(repo_root)
        .args(["for-each-ref", "--format=%(refname) %(objectname)"])
        .args(&patterns)
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let text = String::from_utf8_lossy(&out.stdout);
    let shas: HashMap<&str, &str> = text.lines().filter_map(|l| l.split_once(' ')).collect();
    let lookup = |full: &str| shas.get(full).map(|sha| (*sha).to_string());
    Some((head_sha, existing_candidates(names, current_branch, lookup)))
}

/// The candidate `HEAD` is fewest commits ahead of: one `for-each-ref --format=%(ahead-behind:…)` for all of them
/// (Git 2.41+), else one `rev-list --count` each.
fn nearest(repo_root: &Path, head_sha: &str, candidates: &[Candidate]) -> Option<Candidate> {
    let counts = ahead_counts(repo_root, head_sha, candidates);
    candidates
        .iter()
        .zip(counts)
        .filter_map(|(candidate, ahead)| ahead.map(|n| (n, candidate)))
        .min_by_key(|(n, _)| *n)
        .map(|(_, candidate)| candidate.clone())
}

fn ahead_counts(repo_root: &Path, head_sha: &str, candidates: &[Candidate]) -> Vec<Option<u64>> {
    static NO_AHEAD_BEHIND: AtomicBool = AtomicBool::new(false);
    if !NO_AHEAD_BEHIND.load(Ordering::Relaxed) {
        let out = git_cmd(repo_root)
            .arg("for-each-ref")
            .arg(format!("--format=%(refname) %(ahead-behind:{head_sha})"))
            .args(candidates.iter().map(|c| c.full_ref.as_str()))
            .output()
            .ok();
        match out {
            Some(out) if out.status.success() => {
                let text = String::from_utf8_lossy(&out.stdout);
                let behind: HashMap<&str, u64> =
                    text.lines().filter_map(parse_ahead_behind).collect();
                return candidates
                    .iter()
                    .map(|c| behind.get(c.full_ref.as_str()).copied())
                    .collect();
            }
            // An older git rejects the atom: remember it and count one by one from now on.
            Some(_) => NO_AHEAD_BEHIND.store(true, Ordering::Relaxed),
            None => return vec![None; candidates.len()],
        }
    }
    candidates
        .iter()
        .map(|c| {
            let out = git_cmd(repo_root)
                .args(["rev-list", "--count", &format!("{}..{head_sha}", c.sha)])
                .output()
                .ok()
                .filter(|o| o.status.success())?;
            String::from_utf8_lossy(&out.stdout).trim().parse().ok()
        })
        .collect()
}

/// `refs/remotes/origin/staging 0 2` → (`refs/remotes/origin/staging`, 2): the second count is how many commits `HEAD` has
/// that the ref does not, `rev-list --count <ref>..HEAD`.
fn parse_ahead_behind(line: &str) -> Option<(&str, u64)> {
    let mut parts = line.rsplitn(3, ' ');
    let behind = parts.next()?.parse().ok()?;
    let _ahead = parts.next()?;
    Some((parts.next()?, behind))
}

fn merge_base(repo_root: &Path, base_sha: &str, head_sha: &str) -> Option<String> {
    let out = git_cmd(repo_root)
        .args(["merge-base", base_sha, head_sha])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!sha.is_empty()).then_some(sha)
}

fn cache_key(common: &Path, head_sha: &str, pr: Option<&str>, candidates: &[Candidate]) -> String {
    let mut key = format!(
        "{}\n{head_sha}\n{}",
        path_norm_key(&common.to_string_lossy()),
        pr.unwrap_or("")
    );
    for c in candidates {
        key.push('\n');
        key.push_str(&c.name);
        key.push('=');
        key.push_str(&c.full_ref);
        key.push('=');
        key.push_str(&c.sha);
    }
    key
}

/// Insertion-ordered map that forgets its oldest entry past `MAX_CACHED`.
#[derive(Default)]
struct ChoiceCache {
    entries: HashMap<String, BaseChoice>,
    order: VecDeque<String>,
}

impl ChoiceCache {
    fn get(&self, key: &str) -> Option<BaseChoice> {
        self.entries.get(key).cloned()
    }

    fn insert(&mut self, key: String, choice: BaseChoice) {
        if self.entries.insert(key.clone(), choice).is_none() {
            self.order.push_back(key);
        }
        while self.order.len() > MAX_CACHED {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
    }
}

fn cache() -> &'static Mutex<ChoiceCache> {
    static CACHE: OnceLock<Mutex<ChoiceCache>> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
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

    fn commit(dir: &Path, name: &str) {
        std::fs::write(dir.join(name), format!("{name}\n")).unwrap();
        git(dir, &["add", "."]);
        git(dir, &["commit", "-q", "-m", name]);
    }

    /// master: root, m1 · staging (from m1): c1..c3 · master then gains m2 · `feat/staging-task` from staging with one commit,
    /// `feat/main-task` from master with one commit. Remote-tracking refs mirror master and staging.
    fn fixture() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("eliv-base-{}", ulid::Ulid::new()));
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q", "-b", "master"]);
        commit(&dir, "root");
        commit(&dir, "m1");
        git(&dir, &["checkout", "-q", "-b", "staging"]);
        for c in ["c1", "c2", "c3"] {
            commit(&dir, c);
        }
        git(&dir, &["checkout", "-q", "master"]);
        commit(&dir, "m2");
        git(
            &dir,
            &["update-ref", "refs/remotes/origin/master", "master"],
        );
        git(&dir, &["update-ref", "refs/remotes/origin/staging", "staging"]);
        git(
            &dir,
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/master",
            ],
        );
        git(
            &dir,
            &["checkout", "-q", "-b", "feat/main-task", "origin/master"],
        );
        commit(&dir, "main-change");
        git(
            &dir,
            &["checkout", "-q", "-b", "feat/staging-task", "origin/staging"],
        );
        commit(&dir, "task");
        dir
    }

    #[test]
    fn candidates_put_the_pr_base_and_default_first_without_repeats() {
        let configured = vec![
            "origin/staging".to_string(),
            " origin/master ".to_string(),
            "-x".to_string(),
        ];
        assert_eq!(
            candidate_names(Some("staging"), Some("origin/master"), &configured),
            vec![
                "origin/staging",
                "origin/master",
                "origin/main",
                "main",
                "master"
            ]
        );
        assert_eq!(
            parse_ahead_behind("refs/remotes/origin/staging 0 2"),
            Some(("refs/remotes/origin/staging", 2))
        );
    }

    #[test]
    fn nearest_base_wins_per_branch_and_the_pr_base_overrides_it() {
        let dir = fixture();
        let bases = vec!["origin/staging".to_string()];
        let staging_task =
            resolve_branch_base(&dir, Some("feat/staging-task"), &bases, None).expect("base");
        assert_eq!(staging_task.base_ref, "origin/staging");
        assert_eq!(staging_task.fork_sha, git(&dir, &["rev-parse", "staging"]));
        // Cached by commit IDs: the same answer again without git.
        assert_eq!(
            resolve_branch_base(&dir, Some("feat/staging-task"), &bases, None),
            Some(staging_task)
        );

        // Without the configured base, only master-like bases exist.
        let unconfigured =
            resolve_branch_base(&dir, Some("feat/staging-task"), &[], None).expect("base");
        assert_eq!(unconfigured.base_ref, "origin/master");

        // A pull request into master is what reviewers see, even though staging is nearer.
        let pr =
            resolve_branch_base(&dir, Some("feat/staging-task"), &bases, Some("master")).expect("base");
        assert_eq!(pr.base_ref, "origin/master");
        // A pull request base that was never fetched falls back to the nearest.
        let unfetched =
            resolve_branch_base(&dir, Some("feat/staging-task"), &bases, Some("gone")).expect("base");
        assert_eq!(unfetched.base_ref, "origin/staging");

        git(&dir, &["checkout", "-q", "feat/main-task"]);
        let main_task = resolve_branch_base(&dir, Some("feat/main-task"), &bases, None).expect("base");
        assert_eq!(main_task.base_ref, "origin/master");
        assert_eq!(main_task.fork_sha, git(&dir, &["rev-parse", "master"]));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_tie_goes_to_the_default_branch() {
        let dir = fixture();
        // staging catches up with master: a branch cut from master is now equally near both.
        git(&dir, &["update-ref", "refs/remotes/origin/staging", "master"]);
        git(&dir, &["checkout", "-q", "feat/main-task"]);
        let choice = resolve_branch_base(
            &dir,
            Some("feat/main-task"),
            &["origin/staging".to_string()],
            None,
        )
        .expect("base");
        assert_eq!(choice.base_ref, "origin/master");
        let _ = std::fs::remove_dir_all(dir);
    }
}
