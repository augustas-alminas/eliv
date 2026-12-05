//! GitHub step pack: `github.pr.list`, `github.pr.review`, `github.pr.comment`,
//! `github.pr.label`, and legacy `action.github_pr`.

use super::ServerStepPack;
use crate::workflow_runner::StepRuntime;
use eliv_workflow::{BoxFuture, StepContext, StepOutcome};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const GH_ACTION_TIMEOUT: Duration = Duration::from_secs(20);
const GH_MAX_OUTPUT_BYTES: usize = 64 * 1024;

pub(crate) struct GithubStepPack;

impl ServerStepPack for GithubStepPack {
    fn pack_id(&self) -> &'static str {
        "github"
    }

    fn handles(&self, node_kind: &str) -> bool {
        matches!(
            node_kind,
            "github.pr.list"
                | "github.pr.review"
                | "github.pr.comment"
                | "github.pr.label"
                | "action.github_pr"
        )
    }

    fn execute<'a>(
        &'a self,
        runtime: &'a StepRuntime,
        ctx: &'a StepContext,
    ) -> BoxFuture<'a, StepOutcome> {
        Box::pin(async move {
            match ctx.node_kind.as_str() {
                "github.pr.list" => run_github_pr_list(runtime, ctx).await,
                "github.pr.review" => {
                    let verdict = ctx
                        .inputs
                        .get("verdict")
                        .and_then(Value::as_str)
                        .unwrap_or("comment")
                        .trim()
                        .to_ascii_lowercase();
                    run_github_pr_op(runtime, ctx, &verdict).await
                }
                "github.pr.comment" => run_github_pr_op(runtime, ctx, "comment").await,
                "github.pr.label" => run_github_pr_op(runtime, ctx, "add_label").await,
                "action.github_pr" => {
                    let op = ctx
                        .inputs
                        .get("operation")
                        .and_then(Value::as_str)
                        .unwrap_or("comment")
                        .trim()
                        .to_ascii_lowercase();
                    let normalized = if op == "label" { "add_label" } else { op.as_str() };
                    run_github_pr_op(runtime, ctx, normalized).await
                }
                other => StepOutcome::Failed {
                    error: format!("Unsupported GitHub step kind '{other}'"),
                    trace: None,
                },
            }
        })
    }
}

async fn run_github_pr_list(runtime: &StepRuntime, ctx: &StepContext) -> StepOutcome {
    let repo = ctx
        .inputs
        .get("repo")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| runtime.resolve_project_github_slug());
    let Some(repo) = repo.filter(|r| !r.is_empty()) else {
        return StepOutcome::ok(
            vec!["error".to_string()],
            json!({
                "prs": [],
                "count": 0,
                "error": "github.pr.list requires a target repository (`owner/repo`) or project with a GitHub remote"
            }),
        );
    };
    let base_branch = ctx
        .inputs
        .get("base_branch")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let ignore_drafts = ctx
        .inputs
        .get("ignore_drafts")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let limit = ctx
        .inputs
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(20)
        .clamp(1, 50) as usize;

    let repo_task = repo.clone();
    let fetched = tokio::task::spawn_blocking(move || {
        crate::workflow_triggers::fetch_open_prs_with_files(&repo_task, limit)
    })
    .await;

    match fetched {
        Ok(Some(prs)) => {
            let items: Vec<Value> = prs
                .into_iter()
                .filter(|pr| !(ignore_drafts && pr.is_draft))
                .filter(|pr| {
                    base_branch
                        .as_deref()
                        .is_none_or(|b| pr.base_ref_name.eq_ignore_ascii_case(b))
                })
                .map(|pr| {
                    let dedup_key = format!("pr:{}#{}@{}", repo, pr.number, pr.head_ref_oid);
                    json!({
                        "dedup_key": dedup_key,
                        "repo": repo,
                        "number": pr.number,
                        "title": pr.title,
                        "url": pr.url,
                        "is_draft": pr.is_draft,
                        "head_sha": pr.head_ref_oid,
                        "head_branch": pr.head_ref_name,
                        "base_branch": pr.base_ref_name,
                        "author": pr.author,
                        "updated_at": pr.updated_at,
                        "files": pr.files,
                    })
                })
                .collect();
            let count = items.len();
            StepOutcome::ok(
                vec!["out".to_string()],
                json!({
                    "repo": repo,
                    "prs": items,
                    "count": count,
                }),
            )
        }
        Ok(None) => StepOutcome::ok(
            vec!["error".to_string()],
            json!({
                "repo": repo,
                "prs": [],
                "count": 0,
                "error": format!("Failed to fetch open PRs for '{repo}' via gh api graphql")
            }),
        ),
        Err(join_err) => StepOutcome::Failed {
            error: format!("GitHub PR list task failed: {join_err}"),
            trace: None,
        },
    }
}

async fn run_github_pr_op(
    runtime: &StepRuntime,
    ctx: &StepContext,
    operation: &str,
) -> StepOutcome {
    let operation = operation.to_string();
    let repo = ctx
        .inputs
        .get("repo")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            ctx.trigger_payload
                .get("repo")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .or_else(|| runtime.resolve_project_github_slug());
    let Some(repo) = repo.filter(|r| !r.is_empty()) else {
        return StepOutcome::Failed {
            error: format!("{} requires a target repository (`owner/repo`)", ctx.node_kind),
            trace: None,
        };
    };

    let pr_number =
        extract_pr_number(&ctx.inputs).or_else(|| extract_pr_number(&ctx.trigger_payload));
    let Some(pr_number) = pr_number else {
        return StepOutcome::Failed {
            error: format!("{} requires a valid positive PR number", ctx.node_kind),
            trace: None,
        };
    };

    let body = ctx
        .inputs
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let comments = ctx
        .inputs
        .get("comments")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let label = ctx
        .inputs
        .get("label")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| body.trim().to_string());

    let op_clone = operation.clone();
    let repo_clone = repo.clone();
    let run_res = tokio::task::spawn_blocking(move || {
        execute_gh_pr_action(&op_clone, &repo_clone, pr_number, &body, &comments, &label)
    })
    .await;

    match run_res {
        Ok(Ok(stdout)) => StepOutcome::ok(
            vec!["out".to_string()],
            json!({
                "ok": true,
                "operation": operation,
                "repo": repo,
                "pr_number": pr_number,
                "result": stdout,
            }),
        ),
        Ok(Err(err_msg)) => StepOutcome::ok(
            vec!["error".to_string()],
            json!({
                "ok": false,
                "operation": operation,
                "repo": repo,
                "pr_number": pr_number,
                "result": { "error": err_msg },
            }),
        ),
        Err(join_err) => StepOutcome::Failed {
            error: format!("GitHub PR action task failed: {join_err}"),
            trace: None,
        },
    }
}

fn extract_pr_number(val: &Value) -> Option<u64> {
    for key in ["pr_number", "number"] {
        if let Some(v) = val.get(key) {
            if let Some(n) = v.as_u64().filter(|&n| n > 0) {
                return Some(n);
            }
            if let Some(s) = v.as_str()
                && let Ok(n) = s.trim().parse::<u64>()
                && n > 0
            {
                return Some(n);
            }
        }
    }
    None
}

fn execute_gh_pr_action(
    operation: &str,
    repo: &str,
    pr_number: u64,
    body: &str,
    comments: &[Value],
    label: &str,
) -> Result<Value, String> {
    let pr_str = pr_number.to_string();
    let mut cmd = Command::new("gh");
    cmd.env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1")
        .env_remove("ELIV_UI_TOKEN")
        .env_remove("ELIV_SHUTDOWN_TOKEN")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut stdin_payload: Option<String> = None;
    match operation {
        "comment" if comments.is_empty() => {
            cmd.args(["pr", "comment", &pr_str, "--repo", repo, "--body", body])
                .stdin(Stdio::null());
        }
        "approve" if comments.is_empty() => {
            let mut args = vec!["pr", "review", &pr_str, "--repo", repo, "--approve"];
            if !body.trim().is_empty() {
                args.push("--body");
                args.push(body);
            }
            cmd.args(args).stdin(Stdio::null());
        }
        "request_changes" if comments.is_empty() => {
            cmd.args([
                "pr",
                "review",
                &pr_str,
                "--repo",
                repo,
                "--request-changes",
                "--body",
                body,
            ])
            .stdin(Stdio::null());
        }
        "approve" | "request_changes" | "comment" => {
            let event = match operation {
                "approve" => "APPROVE",
                "request_changes" => "REQUEST_CHANGES",
                _ => "COMMENT",
            };
            let endpoint = format!("repos/{repo}/pulls/{pr_number}/reviews");
            cmd.args(["api", &endpoint, "-X", "POST", "--input", "-"])
                .stdin(Stdio::piped());
            stdin_payload = Some(
                json!({
                    "event": event,
                    "body": body,
                    "comments": comments,
                })
                .to_string(),
            );
        }
        "add_label" => {
            if label.is_empty() {
                return Err("add_label operation requires a non-empty label".to_string());
            }
            cmd.args(["pr", "edit", &pr_str, "--repo", repo, "--add-label", label])
                .stdin(Stdio::null());
        }
        other => {
            return Err(format!("Unsupported GitHub PR operation '{other}'"));
        }
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn `gh`: {e}"))?;
    if let Some(payload) = stdin_payload
        && let Some(mut stdin) = child.stdin.take()
    {
        let _ = stdin.write_all(payload.as_bytes());
    }

    let deadline = Instant::now() + GH_ACTION_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut out_bytes = Vec::new();
                let mut err_bytes = Vec::new();
                if let Some(out) = child.stdout.take() {
                    let _ = out.take(GH_MAX_OUTPUT_BYTES as u64).read_to_end(&mut out_bytes);
                }
                if let Some(err) = child.stderr.take() {
                    let _ = err.take(GH_MAX_OUTPUT_BYTES as u64).read_to_end(&mut err_bytes);
                }
                let stdout = String::from_utf8_lossy(&out_bytes).trim().to_string();
                let stderr = String::from_utf8_lossy(&err_bytes).trim().to_string();
                if status.success() {
                    return Ok(serde_json::from_str(&stdout).unwrap_or(Value::String(stdout)));
                }
                return Err(if stderr.is_empty() { stdout } else { stderr });
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("gh command timed out after 20s".to_string());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(format!("Failed waiting on `gh`: {e}")),
        }
    }
}
