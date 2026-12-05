//! Background workflow triggers (`trigger.schedule`, `trigger.github_pr`, `trigger.poll_command`)
//! and idempotent seeding of built-in starter templates.
//!
//! Safety invariants:
//! - Desktop sleep/wake never floods runs: schedules skip missed fires unless `catch_up_latest`
//!   is explicitly enabled, and pollers enforce `wake_burst_cap` (`0` = unlimited), recording
//!   excess items as `skipped_burst` in `trigger_cursors`.
//! - All subprocess calls (`gh`, poll commands) run off async worker threads via `spawn_blocking`
//!   with `CREATE_NO_WINDOW`, bounded timeouts, and `ELIV_UI_TOKEN` scrubbed.

use crate::state::AppState;
use crate::workflow_runner::StartRunRequest;
use eliv_core::db::Db;
use eliv_core::types::now_ms;
use eliv_core::workflows::{
    NewWorkflowTemplate, ProjectWorkflowRecord, TriggerCursorState, UpsertTriggerCursor,
    WorkflowTriggerKind,
};
use eliv_workflow::{
    CronSchedule, GraphNode, ScheduleDecision, WorkflowGraph, builtin_templates, lookup_path,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{debug, warn};

const TICK_INTERVAL: Duration = Duration::from_secs(30);
const POLL_CMD_TIMEOUT: Duration = Duration::from_secs(20);
const POLL_CMD_MAX_OUTPUT_BYTES: usize = 256 * 1024;
const CRON_CURSOR_KEY: &str = "cron:last_fire";

const WATCH_PRS_GRAPHQL: &str = r#"query($owner: String!, $name: String!, $n: Int!) {
  repository(owner: $owner, name: $name) {
    pullRequests(states: OPEN, first: $n, orderBy: { field: UPDATED_AT, direction: DESC }) {
      nodes {
        number
        title
        url
        isDraft
        headRefOid
        headRefName
        baseRefName
        updatedAt
        author { login }
        files(first: 100) {
          nodes { path }
        }
      }
    }
  }
}"#;

/// Seeds built-in starter workflow templates idempotently (inserts only if slug is absent).
pub fn seed_builtin_templates(db: &Db) {
    for tpl in builtin_templates() {
        match db.get_workflow_template_by_slug(tpl.slug) {
            Ok(Some(_)) => {}
            Ok(None) => {
                let Ok(graph_json) = tpl.graph.to_json_pretty() else {
                    continue;
                };
                if let Err(err) = db.create_workflow_template(NewWorkflowTemplate {
                    id: tpl.id.to_string(),
                    slug: tpl.slug.to_string(),
                    name: tpl.name.to_string(),
                    description: tpl.description.to_string(),
                    graph_json,
                    schema_version: i64::from(tpl.graph.schema_version),
                    builtin: true,
                }) {
                    warn!(slug = tpl.slug, error = %err, "failed to seed built-in workflow template");
                }
            }
            Err(err) => {
                warn!(slug = tpl.slug, error = %err, "failed checking built-in workflow template");
            }
        }
    }
}

/// Spawns the background trigger scheduler & poller loop for enabled `project_workflows`.
pub fn spawn_trigger_loop(state: &Arc<AppState>) {
    let state = Arc::clone(state);
    tokio::spawn(async move {
        let mut last_polled: HashMap<String, Instant> = HashMap::new();
        let mut interval = tokio::time::interval(TICK_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            tick_enabled_bindings(&state, &mut last_polled).await;
        }
    });
}

async fn tick_enabled_bindings(state: &Arc<AppState>, last_polled: &mut HashMap<String, Instant>) {
    let bindings = match state.db.list_project_workflows(None) {
        Ok(list) => list,
        Err(err) => {
            warn!(error = %err, "trigger loop failed to list bindings");
            return;
        }
    };

    let now_minute = now_ms().div_euclid(60_000);
    for binding in bindings.into_iter().filter(|b| b.enabled) {
        let Ok(Some(tpl)) = state.db.get_workflow_template(&binding.template_id) else {
            continue;
        };
        let Ok(graph) = WorkflowGraph::from_json_str(&tpl.graph_json) else {
            continue;
        };
        let Some(trigger_node) = graph.nodes.iter().find(|n| {
            matches!(
                n.kind.as_str(),
                "trigger.schedule" | "trigger.github_pr" | "trigger.poll_command"
            )
        }) else {
            continue;
        };

        match trigger_node.kind.as_str() {
            "trigger.schedule" => {
                process_schedule_binding(state, &binding, trigger_node, now_minute).await;
            }
            "trigger.github_pr" => {
                process_github_pr_binding(state, &binding, trigger_node, last_polled).await;
            }
            "trigger.poll_command" => {
                process_poll_command_binding(state, &binding, trigger_node, last_polled).await;
            }
            _ => {}
        }
    }
}

async fn process_schedule_binding(
    state: &Arc<AppState>,
    binding: &ProjectWorkflowRecord,
    trigger_node: &GraphNode,
    now_minute: i64,
) {
    let cron_expr = effective_str(binding, trigger_node, "cron").unwrap_or_default();
    if cron_expr.is_empty() {
        return;
    }
    let catch_up_latest = effective_bool(binding, trigger_node, "catch_up_latest").unwrap_or(false);
    let Ok(schedule) = CronSchedule::parse(&cron_expr) else {
        warn!(binding_id = %binding.id, cron = %cron_expr, "invalid cron schedule on binding");
        return;
    };

    let last_fire = state
        .db
        .get_trigger_cursor(&binding.id, CRON_CURSOR_KEY)
        .ok()
        .flatten()
        .and_then(|c| c.payload)
        .and_then(|v| v.get("minute").and_then(Value::as_i64));

    // Seed cursor on first sight if current minute doesn't match so enabling a schedule doesn't
    // retroactively fire an old tick.
    if last_fire.is_none() && !schedule.matches_unix_minute(now_minute) {
        let _ = state.db.upsert_trigger_cursor(UpsertTriggerCursor {
            binding_id: binding.id.clone(),
            dedup_key: CRON_CURSOR_KEY.to_string(),
            state: TriggerCursorState::Ignored,
            payload: Some(json!({ "minute": now_minute, "seeded": true })),
        });
        return;
    }

    match schedule.evaluate_tick(last_fire, now_minute, catch_up_latest) {
        ScheduleDecision::NoFire => {}
        ScheduleDecision::Fire {
            scheduled_minute,
            catch_up,
        } => {
            let _ = state.db.upsert_trigger_cursor(UpsertTriggerCursor {
                binding_id: binding.id.clone(),
                dedup_key: CRON_CURSOR_KEY.to_string(),
                state: TriggerCursorState::Fired,
                payload: Some(json!({
                    "minute": now_minute,
                    "scheduled_minute": scheduled_minute,
                    "catch_up": catch_up,
                })),
            });
            let _ = state
                .workflows
                .start_run(
                    Arc::clone(state),
                    StartRunRequest {
                        template_id: None,
                        binding_id: Some(binding.id.clone()),
                        project_id: binding.project_id.clone(),
                        trigger_kind: Some(WorkflowTriggerKind::Schedule),
                        trigger_summary: Some(if catch_up {
                            format!("{} (catch-up)", binding.name)
                        } else {
                            format!("{} ({})", binding.name, cron_expr)
                        }),
                        trigger_payload: json!({
                            "cron": cron_expr,
                            "scheduled_minute": scheduled_minute,
                            "fired_minute": now_minute,
                            "catch_up": catch_up,
                        }),
                        attachments: vec![],
                        dry_run: false,
                        simulations: BTreeMap::new(),
                        wait: false,
                    },
                )
                .await;
        }
    }
}

async fn process_github_pr_binding(
    state: &Arc<AppState>,
    binding: &ProjectWorkflowRecord,
    trigger_node: &GraphNode,
    last_polled: &mut HashMap<String, Instant>,
) {
    let poll_secs = effective_u64(binding, trigger_node, "poll_interval_secs")
        .unwrap_or(120)
        .max(30);
    if !is_poll_due(last_polled, &binding.id, Duration::from_secs(poll_secs)) {
        return;
    }

    let repo = effective_str(binding, trigger_node, "repo")
        .filter(|s| !s.is_empty())
        .or_else(|| resolve_binding_github_slug(state, binding));
    let Some(repo) = repo else {
        debug!(binding_id = %binding.id, "trigger.github_pr skipped: no GitHub repo configured or detected");
        return;
    };
    let base_branch = effective_str(binding, trigger_node, "base_branch").filter(|s| !s.is_empty());
    let ignore_drafts = effective_bool(binding, trigger_node, "ignore_drafts").unwrap_or(true);
    let burst_cap = effective_u64(binding, trigger_node, "wake_burst_cap").unwrap_or(3) as usize;

    let repo_for_task = repo.clone();
    let fetched =
        tokio::task::spawn_blocking(move || fetch_open_prs_with_files(&repo_for_task, 20))
            .await
            .ok()
            .flatten();
    let Some(prs) = fetched else {
        return;
    };

    let filtered: Vec<(String, String, Value)> = prs
        .into_iter()
        .filter(|pr| !(ignore_drafts && pr.is_draft))
        .filter(|pr| {
            base_branch
                .as_deref()
                .is_none_or(|b| pr.base_ref_name.eq_ignore_ascii_case(b))
        })
        .map(|pr| {
            let key = format!("pr:{}#{}@{}", repo, pr.number, pr.head_ref_oid);
            let summary = format!("PR #{}: {}", pr.number, pr.title);
            let payload = json!({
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
            });
            (key, summary, payload)
        })
        .collect();

    dispatch_deduped_items(
        state,
        binding,
        WorkflowTriggerKind::GithubPr,
        filtered,
        burst_cap,
    )
    .await;
}

async fn process_poll_command_binding(
    state: &Arc<AppState>,
    binding: &ProjectWorkflowRecord,
    trigger_node: &GraphNode,
    last_polled: &mut HashMap<String, Instant>,
) {
    let poll_secs = effective_u64(binding, trigger_node, "poll_interval_secs")
        .unwrap_or(300)
        .max(30);
    if !is_poll_due(last_polled, &binding.id, Duration::from_secs(poll_secs)) {
        return;
    }

    let command = effective_str(binding, trigger_node, "command").unwrap_or_default();
    if command.is_empty() {
        return;
    }
    let dedup_path = effective_str(binding, trigger_node, "dedup_key")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "id".to_string());
    let burst_cap = effective_u64(binding, trigger_node, "wake_burst_cap").unwrap_or(3) as usize;

    let work_dir = binding
        .project_id
        .as_deref()
        .and_then(|pid| state.db.get_project(pid).ok().flatten())
        .map(|p| std::path::PathBuf::from(p.root_path))
        .unwrap_or_else(|| state.data_dir.clone());

    let cmd_clone = command.clone();
    let parsed = tokio::task::spawn_blocking(move || run_poll_command_json(&cmd_clone, &work_dir))
        .await
        .ok()
        .flatten();
    let Some(val) = parsed else {
        return;
    };

    let raw_items: Vec<Value> = match val {
        Value::Array(arr) => arr,
        other if other.is_object() => vec![other],
        _ => return,
    };

    let items: Vec<(String, String, Value)> = raw_items
        .into_iter()
        .filter_map(|item| {
            let key_val = lookup_path(&item, &dedup_path)?;
            let key_str = match key_val {
                Value::String(s) if !s.trim().is_empty() => s.trim().to_string(),
                Value::Number(n) => n.to_string(),
                _ => return None,
            };
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .map(|t| format!("{}: {t}", binding.name))
                .unwrap_or_else(|| format!("{} ({key_str})", binding.name));
            Some((format!("cmd:{key_str}"), title, item))
        })
        .collect();

    dispatch_deduped_items(
        state,
        binding,
        WorkflowTriggerKind::PollCommand,
        items,
        burst_cap,
    )
    .await;
}

/// Applies SQLite `trigger_cursors` deduplication and `wake_burst_cap` (`0` = unlimited).
/// Returns `(triggered_keys, skipped_burst_keys)` for deterministic testing.
pub(crate) fn partition_unseen_items(
    db: &Db,
    binding_id: &str,
    items: Vec<(String, String, Value)>,
    burst_cap: usize,
) -> (Vec<(String, String, Value)>, Vec<String>) {
    let mut to_trigger = Vec::new();
    let mut skipped_burst = Vec::new();

    for (key, summary, payload) in items {
        let already_seen = db
            .get_trigger_cursor(binding_id, &key)
            .ok()
            .flatten()
            .is_some();
        if already_seen {
            continue;
        }
        let within_cap = burst_cap == 0 || to_trigger.len() < burst_cap;
        if within_cap {
            let _ = db.upsert_trigger_cursor(UpsertTriggerCursor {
                binding_id: binding_id.to_string(),
                dedup_key: key.clone(),
                state: TriggerCursorState::Fired,
                payload: Some(json!({ "summary": summary })),
            });
            to_trigger.push((key, summary, payload));
        } else {
            let _ = db.upsert_trigger_cursor(UpsertTriggerCursor {
                binding_id: binding_id.to_string(),
                dedup_key: key.clone(),
                state: TriggerCursorState::SkippedBurst,
                payload: Some(json!({ "summary": summary, "reason": "wake_burst_cap" })),
            });
            skipped_burst.push(key);
        }
    }

    (to_trigger, skipped_burst)
}

async fn dispatch_deduped_items(
    state: &Arc<AppState>,
    binding: &ProjectWorkflowRecord,
    trigger_kind: WorkflowTriggerKind,
    items: Vec<(String, String, Value)>,
    burst_cap: usize,
) {
    let (to_trigger, skipped_burst) =
        partition_unseen_items(&state.db, &binding.id, items, burst_cap);
    if !skipped_burst.is_empty() {
        debug!(
            binding_id = %binding.id,
            skipped = skipped_burst.len(),
            cap = burst_cap,
            "wake_burst_cap suppressed excess poll items"
        );
    }
    for (_key, summary, payload) in to_trigger {
        let _ = state
            .workflows
            .start_run(
                Arc::clone(state),
                StartRunRequest {
                    template_id: None,
                    binding_id: Some(binding.id.clone()),
                    project_id: binding.project_id.clone(),
                    trigger_kind: Some(trigger_kind),
                    trigger_summary: Some(summary),
                    trigger_payload: payload,
                    attachments: vec![],
                    dry_run: false,
                    simulations: BTreeMap::new(),
                    wait: false,
                },
            )
            .await;
    }
}

fn is_poll_due(last_polled: &mut HashMap<String, Instant>, binding_id: &str, interval: Duration) -> bool {
    let now = Instant::now();
    if let Some(prev) = last_polled.get(binding_id)
        && now.duration_since(*prev) < interval
    {
        return false;
    }
    last_polled.insert(binding_id.to_string(), now);
    true
}

fn effective_str(binding: &ProjectWorkflowRecord, node: &GraphNode, key: &str) -> Option<String> {
    binding
        .params
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            node.config
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .map(str::to_string)
}

fn effective_bool(binding: &ProjectWorkflowRecord, node: &GraphNode, key: &str) -> Option<bool> {
    binding
        .params
        .get(key)
        .and_then(Value::as_bool)
        .or_else(|| node.config.get(key).and_then(Value::as_bool))
}

fn effective_u64(binding: &ProjectWorkflowRecord, node: &GraphNode, key: &str) -> Option<u64> {
    binding
        .params
        .get(key)
        .and_then(Value::as_u64)
        .or_else(|| node.config.get(key).and_then(Value::as_u64))
}

fn resolve_binding_github_slug(state: &AppState, binding: &ProjectWorkflowRecord) -> Option<String> {
    let pid = binding.project_id.as_deref()?;
    let proj = state.db.get_project(pid).ok().flatten()?;
    let (slug, _) = eliv_core::workspace::repo_git_identity(Path::new(&proj.root_path));
    slug
}

#[derive(Debug, Clone)]
pub(crate) struct WatchedPr {
    pub number: i64,
    pub title: String,
    pub url: String,
    pub is_draft: bool,
    pub head_ref_oid: String,
    pub head_ref_name: String,
    pub base_ref_name: String,
    pub updated_at: String,
    pub author: String,
    pub files: Vec<String>,
}

pub(crate) fn fetch_open_prs_with_files(repo_slug: &str, limit: usize) -> Option<Vec<WatchedPr>> {
    let (owner, name) = repo_slug.split_once('/')?;
    let capped = limit.clamp(1, 50);
    let mut cmd = Command::new("gh");
    cmd.args([
        "api",
        "graphql",
        "-f",
        &format!("query={WATCH_PRS_GRAPHQL}"),
        "-f",
        &format!("owner={owner}"),
        "-f",
        &format!("name={name}"),
        "-F",
        &format!("n={capped}"),
    ])
    .env("GH_PROMPT_DISABLED", "1")
    .env("NO_COLOR", "1")
    .env_remove("ELIV_UI_TOKEN")
    .env_remove("ELIV_SHUTDOWN_TOKEN")
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let out = run_command_timeout(cmd, POLL_CMD_TIMEOUT)?;
    parse_watch_prs_graphql(&out)
}

/// Best-effort fetch of changed file paths for a single GitHub PR via `gh pr view`.
pub(crate) fn fetch_single_pr_files(repo_slug: &str, pr_number: u64) -> Option<Vec<String>> {
    let pr_str = pr_number.to_string();
    let mut cmd = Command::new("gh");
    cmd.args([
        "pr",
        "view",
        &pr_str,
        "--repo",
        repo_slug,
        "--json",
        "files",
    ])
    .env("GH_PROMPT_DISABLED", "1")
    .env("NO_COLOR", "1")
    .env_remove("ELIV_UI_TOKEN")
    .env_remove("ELIV_SHUTDOWN_TOKEN")
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = run_command_timeout(cmd, POLL_CMD_TIMEOUT)?;
    let parsed: Value = serde_json::from_slice(&out).ok()?;
    let arr = parsed.get("files")?.as_array()?;
    Some(
        arr.iter()
            .filter_map(|f| f.get("path").and_then(Value::as_str).map(str::to_string))
            .collect(),
    )
}

#[derive(Deserialize)]
struct WatchGqlResp {
    data: Option<WatchGqlData>,
}
#[derive(Deserialize)]
struct WatchGqlData {
    repository: Option<WatchGqlRepo>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WatchGqlRepo {
    pull_requests: Option<WatchGqlPrConn>,
}
#[derive(Deserialize)]
struct WatchGqlPrConn {
    #[serde(default)]
    nodes: Vec<WatchGqlPrNode>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WatchGqlPrNode {
    number: i64,
    title: String,
    url: String,
    #[serde(default)]
    is_draft: bool,
    #[serde(default)]
    head_ref_oid: String,
    #[serde(default)]
    head_ref_name: String,
    #[serde(default)]
    base_ref_name: String,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    author: Option<WatchGqlAuthor>,
    #[serde(default)]
    files: Option<WatchGqlFilesConn>,
}
#[derive(Deserialize)]
struct WatchGqlAuthor {
    login: String,
}
#[derive(Deserialize)]
struct WatchGqlFilesConn {
    #[serde(default)]
    nodes: Vec<WatchGqlFile>,
}
#[derive(Deserialize)]
struct WatchGqlFile {
    path: String,
}

fn parse_watch_prs_graphql(bytes: &[u8]) -> Option<Vec<WatchedPr>> {
    let parsed: WatchGqlResp = serde_json::from_slice(bytes).ok()?;
    let nodes = parsed.data?.repository?.pull_requests?.nodes;
    Some(
        nodes
            .into_iter()
            .map(|n| WatchedPr {
                number: n.number,
                title: n.title,
                url: n.url,
                is_draft: n.is_draft,
                head_ref_oid: n.head_ref_oid,
                head_ref_name: n.head_ref_name,
                base_ref_name: n.base_ref_name,
                updated_at: n.updated_at,
                author: n.author.map(|a| a.login).unwrap_or_default(),
                files: n
                    .files
                    .map(|f| f.nodes.into_iter().map(|x| x.path).collect())
                    .unwrap_or_default(),
            })
            .collect(),
    )
}

fn run_poll_command_json(command: &str, work_dir: &Path) -> Option<Value> {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut c = Command::new("cmd.exe");
        c.args(["/C", command]).creation_flags(CREATE_NO_WINDOW);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new("sh");
        c.args(["-c", command]);
        c
    };
    cmd.current_dir(work_dir)
        .env_remove("ELIV_UI_TOKEN")
        .env_remove("ELIV_SHUTDOWN_TOKEN")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    let out = run_command_timeout(cmd, POLL_CMD_TIMEOUT)?;
    serde_json::from_slice(&out).ok()
}

fn run_command_timeout(mut cmd: Command, timeout: Duration) -> Option<Vec<u8>> {
    let mut child = cmd.spawn().ok()?;
    let reader = child.stdout.take().map(|r| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = r.take(POLL_CMD_MAX_OUTPUT_BYTES as u64).read_to_end(&mut buf);
            buf
        })
    });
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let bytes = reader.and_then(|h| h.join().ok()).unwrap_or_default();
                return status.success().then_some(bytes);
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(_) => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eliv_core::workflows::NewProjectWorkflow;

    #[test]
    fn seed_builtin_templates_is_idempotent() {
        let db = Db::open_in_memory().unwrap();
        seed_builtin_templates(&db);
        let first = db.list_workflow_templates().unwrap();
        assert_eq!(first.len(), 5);
        assert!(first.iter().all(|t| t.builtin));

        // Second call must not fail or duplicate.
        seed_builtin_templates(&db);
        let second = db.list_workflow_templates().unwrap();
        assert_eq!(second.len(), 5);
    }

    #[test]
    fn dedup_and_wake_burst_cap_record_triggered_and_skipped_burst() {
        let db = Db::open_in_memory().unwrap();
        seed_builtin_templates(&db);
        let binding = db
            .create_project_workflow(NewProjectWorkflow {
                id: "bind-1".to_string(),
                project_id: None,
                template_id: "builtin-pr-review-gate".to_string(),
                name: "Watch PRs".to_string(),
                enabled: true,
                pinned_action: false,
                agent_callable: false,
                params: json!({}),
                autonomy: json!({}),
            })
            .unwrap();

        let items = vec![
            ("pr:o/r#1@aaa".to_string(), "PR #1".to_string(), json!({"number": 1})),
            ("pr:o/r#2@bbb".to_string(), "PR #2".to_string(), json!({"number": 2})),
            ("pr:o/r#3@ccc".to_string(), "PR #3".to_string(), json!({"number": 3})),
            ("pr:o/r#4@ddd".to_string(), "PR #4".to_string(), json!({"number": 4})),
        ];

        let (triggered, skipped) = partition_unseen_items(&db, &binding.id, items.clone(), 2);
        assert_eq!(triggered.len(), 2);
        assert_eq!(skipped, vec!["pr:o/r#3@ccc", "pr:o/r#4@ddd"]);

        let c3 = db.get_trigger_cursor(&binding.id, "pr:o/r#3@ccc").unwrap().unwrap();
        assert_eq!(c3.state, TriggerCursorState::SkippedBurst);

        // Next poll with the exact same items triggers 0 because both triggered and skipped_burst are recorded.
        let (triggered2, skipped2) = partition_unseen_items(&db, &binding.id, items, 2);
        assert!(triggered2.is_empty());
        assert!(skipped2.is_empty());
    }
}
