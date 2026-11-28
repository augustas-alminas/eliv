//! Pull requests through the GitHub CLI (`gh`), which holds the user's login, so ELIV never handles a token. Read-only:
//! ELIV never creates, merges or comments on a pull request. See `docs/workspaces.md`.

use crate::types::PullRequest;
use serde::Deserialize;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// A `gh` call that has not answered by then is abandoned (a network stall must never hold a refresh forever).
const GH_TIMEOUT: Duration = Duration::from_secs(20);

const PR_FIELDS: &str =
    "number,title,state,isDraft,url,reviewDecision,statusCheckRollup,headRefName,baseRefName,updatedAt";

const OPEN_PRS_GRAPHQL: &str = r#"query($q: String!, $n: Int!) {
  search(query: $q, type: ISSUE, first: $n) {
    nodes {
      ... on PullRequest {
        number
        title
        url
        isDraft
        updatedAt
        headRefName
        baseRefName
        reviewDecision
        repository { nameWithOwner }
        commits(last: 1) {
          nodes {
            commit {
              statusCheckRollup { state }
            }
          }
        }
      }
    }
  }
}"#;

/// Whether pull requests can be shown, and why not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GhStatus {
    Ready,
    NotFound,
    NotLoggedIn,
}

impl GhStatus {
    pub fn describe(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::NotFound => "gh not found on PATH; pull requests are hidden",
            Self::NotLoggedIn => "gh is not logged in (`gh auth login`); pull requests are hidden",
        }
    }
}

/// A GitHub repo as `owner/name`, from a remote URL in https, ssh or scp form; `None` for other hosts.
pub fn github_slug(remote_url: &str) -> Option<String> {
    let url = remote_url.trim().trim_end_matches('/');
    let url = url.strip_suffix(".git").unwrap_or(url);
    let at = url.find("github.com")?;
    let rest = &url[at + "github.com".len()..];
    let rest = rest.strip_prefix(':').or_else(|| rest.strip_prefix('/'))?;
    let mut parts = rest.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    if owner.is_empty() || name.is_empty() || parts.next().is_some() {
        return None;
    }
    Some(format!("{owner}/{name}"))
}

/// Pull request links in text (`https://github.com/<owner>/<repo>/pull/<n>`), in first-mention order, without repeats.
pub fn pr_links(text: &str) -> Vec<String> {
    const PREFIX: &str = "https://github.com/";
    let mut out: Vec<String> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(PREFIX) {
        let tail = &rest[at + PREFIX.len()..];
        rest = tail;
        let mut parts = tail.splitn(4, '/');
        let (Some(owner), Some(repo), Some("pull"), Some(more)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let number: String = more.chars().take_while(char::is_ascii_digit).collect();
        let valid = |s: &str| {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        };
        if number.is_empty() || !valid(owner) || !valid(repo) {
            continue;
        }
        let link = format!("{PREFIX}{owner}/{repo}/pull/{number}");
        if !out.contains(&link) {
            out.push(link);
        }
    }
    out
}

/// Whether `gh` is installed and logged in. `gh auth status` checks the login with GitHub, so callers cache this.
pub fn gh_status() -> GhStatus {
    match run(gh(&["auth", "status"])) {
        None => GhStatus::NotFound,
        Some(out) if out.status.success() => GhStatus::Ready,
        Some(_) => GhStatus::NotLoggedIn,
    }
}

/// Pull requests whose head is `branch` in `slug`, at most five, as `gh` lists them (newest first).
pub fn prs_for_branch(slug: &str, branch: &str) -> Option<Vec<PullRequest>> {
    let out = run(gh(&[
        "pr", "list", "--repo", slug, "--head", branch, "--state", "all", "--limit", "5", "--json",
        PR_FIELDS,
    ]))?;
    if !out.status.success() {
        return None;
    }
    let raw: Vec<GhPr> = serde_json::from_slice(&out.stdout).ok()?;
    Some(
        raw.into_iter()
            .map(|pr| to_pull_request(slug, pr, true))
            .collect(),
    )
}

/// One pull request by its URL (marked `own: false` until matched against an own branch or authored open PR).
pub fn pr_by_url(url: &str) -> Option<PullRequest> {
    let slug = url
        .strip_prefix("https://github.com/")
        .and_then(|rest| rest.split("/pull/").next())
        .map(str::to_string)?;
    let out = run(gh(&["pr", "view", url, "--json", PR_FIELDS]))?;
    if !out.status.success() {
        return None;
    }
    let raw: GhPr = serde_json::from_slice(&out.stdout).ok()?;
    Some(to_pull_request(&slug, raw, false))
}

/// The user's open pull requests in any repo of `owner`, newest first, at most `limit` (one GraphQL call with
/// branch, checks rollup and review decision).
pub fn search_open_prs(owner: &str, limit: usize) -> Option<Vec<PullRequest>> {
    let query_arg = format!("query={OPEN_PRS_GRAPHQL}");
    let search_arg = format!("q=is:pr is:open author:@me user:{owner} sort:updated-desc");
    let limit_arg = format!("n={limit}");
    let out = run(gh(&[
        "api",
        "graphql",
        "-f",
        &query_arg,
        "-f",
        &search_arg,
        "-F",
        &limit_arg,
    ]))?;
    if !out.status.success() {
        return None;
    }
    parse_open_prs_graphql(&out.stdout)
}

fn parse_open_prs_graphql(bytes: &[u8]) -> Option<Vec<PullRequest>> {
    let raw: GqlSearchResponse = serde_json::from_slice(bytes).ok()?;
    let nodes = raw.data?.search?.nodes;
    Some(nodes.into_iter().filter_map(GqlPrNode::into_pr).collect())
}

#[derive(Deserialize)]
struct GqlSearchResponse {
    data: Option<GqlSearchData>,
}

#[derive(Deserialize)]
struct GqlSearchData {
    search: Option<GqlSearchConnection>,
}

#[derive(Deserialize)]
struct GqlSearchConnection {
    #[serde(default)]
    nodes: Vec<GqlPrNode>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct GqlPrNode {
    #[serde(default)]
    number: Option<i64>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    is_draft: bool,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    head_ref_name: String,
    #[serde(default)]
    base_ref_name: Option<String>,
    #[serde(default)]
    review_decision: Option<String>,
    #[serde(default)]
    repository: Option<GqlRepo>,
    #[serde(default)]
    commits: Option<GqlCommits>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GqlRepo {
    name_with_owner: String,
}

#[derive(Deserialize)]
struct GqlCommits {
    #[serde(default)]
    nodes: Vec<GqlCommitNode>,
}

#[derive(Deserialize)]
struct GqlCommitNode {
    commit: Option<GqlCommit>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GqlCommit {
    status_check_rollup: Option<GqlRollup>,
}

#[derive(Deserialize)]
struct GqlRollup {
    state: Option<String>,
}

impl GqlPrNode {
    fn into_pr(self) -> Option<PullRequest> {
        let number = self.number?;
        let title = self.title?;
        let url = self.url?;
        let repo = self.repository?.name_with_owner;
        let rollup_state = self
            .commits
            .and_then(|c| c.nodes.into_iter().next())
            .and_then(|n| n.commit)
            .and_then(|c| c.status_check_rollup)
            .and_then(|r| r.state);
        Some(PullRequest {
            repo,
            number,
            title,
            url,
            state: if self.is_draft { "draft" } else { "open" }.to_string(),
            checks: rollup_state_name(rollup_state.as_deref()).to_string(),
            review: map_review_decision(self.review_decision.as_deref()).map(str::to_string),
            head_branch: self.head_ref_name,
            base_branch: self.base_ref_name.filter(|b| !b.is_empty()),
            updated_at: self.updated_at,
            own: true,
        })
    }
}

fn rollup_state_name(state: Option<&str>) -> &'static str {
    match state.map(str::to_ascii_uppercase).as_deref() {
        Some("SUCCESS") => "passing",
        Some("FAILURE" | "ERROR") => "failing",
        Some("PENDING" | "EXPECTED") => "pending",
        _ => "none",
    }
}

fn map_review_decision(decision: Option<&str>) -> Option<&'static str> {
    match decision {
        Some("APPROVED") => Some("approved"),
        Some("CHANGES_REQUESTED") => Some("changes_requested"),
        Some("REVIEW_REQUIRED") => Some("review_required"),
        _ => None,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GhPr {
    number: i64,
    title: String,
    state: String,
    #[serde(default)]
    is_draft: bool,
    url: String,
    #[serde(default)]
    review_decision: Option<String>,
    #[serde(default)]
    status_check_rollup: Vec<GhCheck>,
    #[serde(default)]
    head_ref_name: String,
    #[serde(default)]
    base_ref_name: Option<String>,
    #[serde(default)]
    updated_at: String,
}

/// One entry of `statusCheckRollup`: a check run (`status`, `conclusion`) or a commit status (`state`).
#[derive(Deserialize, Default)]
pub struct GhCheck {
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    conclusion: Option<String>,
    #[serde(default)]
    state: Option<String>,
}

fn to_pull_request(slug: &str, pr: GhPr, own: bool) -> PullRequest {
    let state = match (pr.state.as_str(), pr.is_draft) {
        ("OPEN", true) => "draft",
        ("OPEN", false) => "open",
        ("MERGED", _) => "merged",
        _ => "closed",
    };
    PullRequest {
        repo: slug.to_string(),
        number: pr.number,
        title: pr.title,
        url: pr.url,
        state: state.to_string(),
        checks: check_rollup(&pr.status_check_rollup).to_string(),
        review: map_review_decision(pr.review_decision.as_deref()).map(str::to_string),
        head_branch: pr.head_ref_name,
        base_branch: pr.base_ref_name.filter(|b| !b.is_empty()),
        updated_at: pr.updated_at,
        own,
    }
}

/// One word for a PR's checks: any failure wins, then anything still running, then all passed; `none` without checks.
pub fn check_rollup(checks: &[GhCheck]) -> &'static str {
    if checks.is_empty() {
        return "none";
    }
    let upper = |v: &Option<String>| v.as_deref().unwrap_or("").to_ascii_uppercase();
    let failed = checks.iter().any(|c| {
        matches!(
            upper(&c.conclusion).as_str(),
            "FAILURE" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE"
        ) || matches!(upper(&c.state).as_str(), "FAILURE" | "ERROR")
    });
    if failed {
        return "failing";
    }
    let pending = checks.iter().any(|c| {
        matches!(
            upper(&c.status).as_str(),
            "QUEUED" | "IN_PROGRESS" | "PENDING" | "WAITING" | "REQUESTED"
        ) || matches!(upper(&c.state).as_str(), "PENDING" | "EXPECTED")
    });
    if pending { "pending" } else { "passing" }
}

fn gh(args: &[&str]) -> Command {
    let mut cmd = Command::new("gh");
    cmd.args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Runs a command to completion within `GH_TIMEOUT`, killing it past that. `None` when it cannot start or times out.
fn run(mut cmd: Command) -> Option<Output> {
    let mut child = cmd.spawn().ok()?;
    let deadline = Instant::now() + GH_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return child.wait_with_output().ok(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_github_slugs_from_remote_urls() {
        assert_eq!(
            github_slug("https://github.com/cobalt-labs/parser-kit.git").as_deref(),
            Some("cobalt-labs/parser-kit")
        );
        assert_eq!(
            github_slug("git@github.com:owner/repo.git").as_deref(),
            Some("owner/repo")
        );
        assert_eq!(
            github_slug("ssh://git@github.com/owner/repo").as_deref(),
            Some("owner/repo")
        );
        assert_eq!(
            github_slug("https://user@github.com/owner/repo/").as_deref(),
            Some("owner/repo")
        );
        assert_eq!(github_slug("https://gitlab.com/owner/repo.git"), None);
        assert_eq!(github_slug("https://github.com/owner"), None);
    }

    #[test]
    fn finds_pr_links_once_each_in_mention_order() {
        let text = r#"opened https://github.com/pine/cli/pull/19, see https://github.com/pine/cli/pull/19#issue and
            "url":"https://github.com/pine/docs.site/pull/214/files" not https://github.com/pine/cli/issues/4"#;
        assert_eq!(
            pr_links(text),
            vec![
                "https://github.com/pine/cli/pull/19",
                "https://github.com/pine/docs.site/pull/214"
            ]
        );
    }

    #[test]
    fn maps_gh_json_to_a_compact_pull_request() {
        let raw = r#"{"number":214,"title":"Avoid duplicate webhook retries","state":"OPEN","isDraft":false,
            "url":"https://github.com/pine/cli/pull/214","reviewDecision":"CHANGES_REQUESTED",
            "statusCheckRollup":[{"status":"COMPLETED","conclusion":"SUCCESS"},{"status":"IN_PROGRESS"}],
            "headRefName":"fix/auth-token","baseRefName":"staging","updatedAt":"2026-06-15T10:00:00Z"}"#;
        let pr = to_pull_request("pine/cli", serde_json::from_str(raw).unwrap(), true);
        assert_eq!(pr.base_branch.as_deref(), Some("staging"));
        assert_eq!(pr.state, "open");
        assert_eq!(pr.checks, "pending");
        assert_eq!(pr.review.as_deref(), Some("changes_requested"));
        assert_eq!(pr.head_branch, "fix/auth-token");
        assert!(pr.own);
    }

    #[test]
    fn parses_graphql_open_pull_requests_with_checks_and_review() {
        let raw = r#"{"data":{"search":{"nodes":[
            {"number":14,"title":"Search","url":"https://github.com/maple/sdk/pull/14","isDraft":true,
             "updatedAt":"2026-06-15T10:00:00Z","headRefName":"feat/search","baseRefName":"staging","reviewDecision":"APPROVED",
             "repository":{"nameWithOwner":"maple/sdk"},
             "commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"SUCCESS"}}}]}},
            {"number":15,"title":"Billing","url":"https://github.com/maple/sdk/pull/15","isDraft":false,
             "updatedAt":"2026-06-15T11:00:00Z","headRefName":"feat/billing","reviewDecision":null,
             "repository":{"nameWithOwner":"maple/sdk"},
             "commits":{"nodes":[{"commit":{"statusCheckRollup":null}}]}},
            {"number":16,"title":"Auth","url":"https://github.com/maple/web/pull/16","isDraft":false,
             "updatedAt":"2026-06-15T12:00:00Z","headRefName":"fix/auth","reviewDecision":"CHANGES_REQUESTED",
             "repository":{"nameWithOwner":"maple/web"},
             "commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"FAILURE"}}}]}},
            {}
        ]}}}"#;
        let prs = parse_open_prs_graphql(raw.as_bytes()).unwrap();
        assert_eq!(prs.len(), 3);
        assert_eq!(
            (
                prs[0].repo.as_str(),
                prs[0].number,
                prs[0].state.as_str(),
                prs[0].checks.as_str(),
                prs[0].review.as_deref(),
                prs[0].head_branch.as_str(),
                prs[0].own
            ),
            ("maple/sdk", 14, "draft", "passing", Some("approved"), "feat/search", true)
        );
        assert_eq!(prs[0].base_branch.as_deref(), Some("staging"));
        assert_eq!(prs[1].base_branch, None);
        assert_eq!((prs[1].state.as_str(), prs[1].checks.as_str(), prs[1].review.as_deref()), ("open", "none", None));
        assert_eq!(
            (prs[2].checks.as_str(), prs[2].review.as_deref()),
            ("failing", Some("changes_requested"))
        );
    }

    #[test]
    fn rolls_checks_up_with_failure_first() {
        let check = |status: &str, conclusion: &str, state: &str| GhCheck {
            status: Some(status.to_string()).filter(|s| !s.is_empty()),
            conclusion: Some(conclusion.to_string()).filter(|s| !s.is_empty()),
            state: Some(state.to_string()).filter(|s| !s.is_empty()),
        };
        assert_eq!(check_rollup(&[]), "none");
        assert_eq!(
            check_rollup(&[check("COMPLETED", "SUCCESS", ""), check("", "", "SUCCESS")]),
            "passing"
        );
        assert_eq!(
            check_rollup(&[check("COMPLETED", "SUCCESS", ""), check("QUEUED", "", "")]),
            "pending"
        );
        assert_eq!(
            check_rollup(&[check("QUEUED", "", ""), check("", "", "FAILURE")]),
            "failing"
        );
    }
}
