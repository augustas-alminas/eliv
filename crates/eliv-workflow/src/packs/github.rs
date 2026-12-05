//! GitHub pack: `github.trigger.pr_event`, `github.pr.{list,read,review,comment,label}`,
//! plus legacy deprecated compatibility kinds (`trigger.github_pr`, `action.github_pr`).

use super::WorkflowPack;
use crate::catalog::{
    DynamicPortsKind, NodeRegistry, NodeRole, SideEffectLevel, WidgetKind, deprecated_desc,
    node_desc, out, param_in, policy_in, wire_in,
};
use crate::types::{
    TYPE_BOOL, TYPE_FILES, TYPE_FLOW, TYPE_GITHUB_PR_OP, TYPE_GITHUB_REVIEW_VERDICT, TYPE_JSON,
    TYPE_NUMBER, TYPE_TEXT, TYPE_TOOL,
};
use serde_json::json;

pub struct GithubPack;

impl WorkflowPack for GithubPack {
    fn id(&self) -> &'static str {
        "github"
    }

    fn label(&self) -> &'static str {
        "GitHub"
    }

    fn register_nodes(&self, nodes: &mut NodeRegistry) {
        let descriptors = vec![
            node_desc(
                "github.trigger.pr_event",
                self.id(),
                self.label(),
                NodeRole::Trigger,
                "GitHub PR Event",
                "Triggers on a single GitHub `pull_request` webhook event (`POST /api/webhooks/<binding_id>`).",
                &[
                    "Works locally via `gh webhook forward --events pull_request --url http://127.0.0.1:7420/api/webhooks/<id>`.",
                    "Authenticates every delivery with HMAC-SHA256 (`X-Hub-Signature-256`).",
                ],
                SideEffectLevel::ReadOnly,
                DynamicPortsKind::None,
                vec![
                    param_in("repo", "Repository", TYPE_TEXT, WidgetKind::Text, "Optional `owner/repo` filter (defaults to project remote).", Some(json!(""))),
                    param_in("actions", "Actions", TYPE_TEXT, WidgetKind::Text, "Comma-separated PR webhook actions to accept.", Some(json!("opened,synchronize,reopened"))),
                    param_in("base_branch", "Base branch", TYPE_TEXT, WidgetKind::Text, "Optional target base branch filter.", Some(json!(""))),
                    param_in("ignore_drafts", "Ignore drafts", TYPE_BOOL, WidgetKind::BoolToggle, "Skip draft pull requests.", Some(json!(true))),
                    policy_in("secret_ref", "Webhook secret", TYPE_TEXT, WidgetKind::Text, "Keyring secret ref (`{{secret.NAME}}`) for HMAC verification.", Some(json!("{{secret.GITHUB_WEBHOOK_SECRET}}"))),
                ],
                vec![
                    out("out", "Out", TYPE_FLOW, "Execution flow output."),
                    out("number", "PR #", TYPE_NUMBER, "Pull request number."),
                    out("title", "Title", TYPE_TEXT, "Pull request title."),
                    out("action", "Action", TYPE_TEXT, "Webhook action (`opened`, `synchronize`, etc.)."),
                    out("files", "Changed files", TYPE_FILES, "List of changed file paths."),
                    out("payload", "PR metadata", TYPE_JSON, "Normalized pull request event JSON."),
                ],
            ),
            node_desc(
                "github.pr.list",
                self.id(),
                self.label(),
                NodeRole::Read,
                "List GitHub PRs",
                "Reads open pull requests via `gh` GraphQL for scheduled batch or deduped pipelines.",
                &[
                    "Pairs with `Schedule` -> `Deduplicate Items` -> `For Each Item` or a batch Agent.",
                    "Reuses local `gh` login; never stores a GitHub PAT.",
                ],
                SideEffectLevel::ReadOnly,
                DynamicPortsKind::None,
                vec![
                    wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                    param_in("repo", "Repository", TYPE_TEXT, WidgetKind::Text, "Optional `owner/repo` override (defaults to project remote).", Some(json!(""))),
                    param_in("base_branch", "Base branch", TYPE_TEXT, WidgetKind::Text, "Optional base branch filter.", Some(json!(""))),
                    param_in("ignore_drafts", "Ignore drafts", TYPE_BOOL, WidgetKind::BoolToggle, "Skip draft pull requests.", Some(json!(true))),
                    param_in("limit", "Limit", TYPE_NUMBER, WidgetKind::NumberStepper, "Maximum open PRs to fetch (1..50).", Some(json!(20))),
                ],
                vec![
                    out("out", "Out", TYPE_FLOW, "Activated when PRs are fetched."),
                    out("error", "Error", TYPE_FLOW, "Activated if `gh` fails."),
                    out("prs", "PRs", TYPE_JSON, "Array of open PR objects with `dedup_key`, `number`, `title`, `files`."),
                    out("count", "Count", TYPE_NUMBER, "Number of matching open PRs."),
                ],
            ),
            node_desc(
                "github.pr.read",
                self.id(),
                self.label(),
                NodeRole::Tool,
                "GitHub PR Read",
                "Read-only GitHub PR metadata and diff tool (`gh pr view` / `gh pr diff`) wired into an Agent.",
                &["Reuses local `gh` authentication; zero write permissions."],
                SideEffectLevel::ReadOnly,
                DynamicPortsKind::None,
                vec![
                    policy_in("max_file_bytes", "Max diff bytes", TYPE_NUMBER, WidgetKind::NumberStepper, "Maximum bytes returned per PR diff read.", Some(json!(65536))),
                ],
                vec![out("tool", "Tool", TYPE_TOOL, "Capability wire for an Agent's `tools` port.")],
            ),
            node_desc(
                "github.pr.review",
                self.id(),
                self.label(),
                NodeRole::Action,
                "GitHub PR Review",
                "Submits a PR review verdict (approve, request changes, or comment) with optional inline comments via `gh`.",
                &["Safe by default: `require_approval` is on and strictly non-wirable."],
                SideEffectLevel::Mutating,
                DynamicPortsKind::None,
                vec![
                    wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                    param_in("verdict", "Verdict", TYPE_GITHUB_REVIEW_VERDICT, WidgetKind::EnumSelect, "Review decision.", Some(json!("comment"))),
                    param_in("repo", "Repository", TYPE_TEXT, WidgetKind::Text, "Target `owner/repo` (defaults to trigger repo).", Some(json!(""))),
                    param_in("pr_number", "PR number", TYPE_NUMBER, WidgetKind::NumberStepper, "Target PR number (defaults to trigger PR).", None),
                    param_in("body", "Review body", TYPE_TEXT, WidgetKind::Multiline, "Top-level review summary.", Some(json!(""))),
                    param_in("comments", "Inline comments", TYPE_JSON, WidgetKind::JsonEditor, "Optional structured line comments array.", Some(json!([]))),
                    policy_in("require_approval", "Require approval", TYPE_BOOL, WidgetKind::BoolToggle, "Pause in Waiting strip before posting review to GitHub.", Some(json!(true))),
                ],
                vec![
                    out("out", "Out", TYPE_FLOW, "Activated on success."),
                    out("error", "Error", TYPE_FLOW, "Activated if `gh` fails."),
                    out("ok", "OK?", TYPE_BOOL, "True when the review posted."),
                    out("result", "Result", TYPE_JSON, "GitHub CLI response metadata."),
                ],
            ),
            node_desc(
                "github.pr.comment",
                self.id(),
                self.label(),
                NodeRole::Action,
                "GitHub PR Comment",
                "Posts a conversation comment on a GitHub pull request via `gh`.",
                &["Safe by default: `require_approval` is on and strictly non-wirable."],
                SideEffectLevel::Mutating,
                DynamicPortsKind::None,
                vec![
                    wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                    param_in("repo", "Repository", TYPE_TEXT, WidgetKind::Text, "Target `owner/repo` (defaults to trigger repo).", Some(json!(""))),
                    param_in("pr_number", "PR number", TYPE_NUMBER, WidgetKind::NumberStepper, "Target PR number (defaults to trigger PR).", None),
                    param_in("body", "Comment", TYPE_TEXT, WidgetKind::Multiline, "Markdown comment body.", Some(json!(""))),
                    policy_in("require_approval", "Require approval", TYPE_BOOL, WidgetKind::BoolToggle, "Pause in Waiting strip before posting comment to GitHub.", Some(json!(true))),
                ],
                vec![
                    out("out", "Out", TYPE_FLOW, "Activated on success."),
                    out("error", "Error", TYPE_FLOW, "Activated if `gh` fails."),
                    out("ok", "OK?", TYPE_BOOL, "True when the comment posted."),
                    out("result", "Result", TYPE_JSON, "GitHub CLI response metadata."),
                ],
            ),
            node_desc(
                "github.pr.label",
                self.id(),
                self.label(),
                NodeRole::Action,
                "GitHub PR Label",
                "Adds a label to a GitHub pull request via `gh`.",
                &["Safe by default: `require_approval` is on and strictly non-wirable."],
                SideEffectLevel::Mutating,
                DynamicPortsKind::None,
                vec![
                    wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                    param_in("repo", "Repository", TYPE_TEXT, WidgetKind::Text, "Target `owner/repo` (defaults to trigger repo).", Some(json!(""))),
                    param_in("pr_number", "PR number", TYPE_NUMBER, WidgetKind::NumberStepper, "Target PR number (defaults to trigger PR).", None),
                    param_in("label", "Label", TYPE_TEXT, WidgetKind::Text, "GitHub label name to add.", Some(json!(""))),
                    policy_in("require_approval", "Require approval", TYPE_BOOL, WidgetKind::BoolToggle, "Pause in Waiting strip before labeling PR.", Some(json!(true))),
                ],
                vec![
                    out("out", "Out", TYPE_FLOW, "Activated on success."),
                    out("error", "Error", TYPE_FLOW, "Activated if `gh` fails."),
                    out("ok", "OK?", TYPE_BOOL, "True when the label was added."),
                    out("result", "Result", TYPE_JSON, "GitHub CLI response metadata."),
                ],
            ),
            deprecated_desc(node_desc(
                "trigger.github_pr",
                self.id(),
                self.label(),
                NodeRole::Trigger,
                "Watch GitHub PRs (Legacy)",
                "Legacy polling trigger; prefer `github.trigger.pr_event` (webhook) or `trigger.schedule` -> `github.pr.list` -> `logic.dedup`.",
                &[],
                SideEffectLevel::ReadOnly,
                DynamicPortsKind::None,
                vec![
                    param_in("repo", "Repository", TYPE_TEXT, WidgetKind::Text, "Optional `owner/repo` override.", Some(json!(""))),
                    param_in("base_branch", "Base branch", TYPE_TEXT, WidgetKind::Text, "Optional target base branch filter.", Some(json!(""))),
                    param_in("ignore_drafts", "Ignore drafts", TYPE_BOOL, WidgetKind::BoolToggle, "Skip draft pull requests.", Some(json!(true))),
                    param_in("poll_interval_secs", "Poll interval (s)", TYPE_NUMBER, WidgetKind::NumberStepper, "Seconds between GraphQL polls.", Some(json!(120))),
                    policy_in("wake_burst_cap", "Wake burst cap", TYPE_NUMBER, WidgetKind::NumberStepper, "Max queued PRs per poll after sleep (0 = unlimited).", Some(json!(3))),
                ],
                vec![
                    out("out", "Out", TYPE_FLOW, "Execution flow output."),
                    out("number", "PR #", TYPE_NUMBER, "Pull request number."),
                    out("title", "Title", TYPE_TEXT, "Pull request title."),
                    out("files", "Changed files", TYPE_FILES, "List of changed file paths."),
                    out("payload", "PR metadata", TYPE_JSON, "Full pull request metadata JSON."),
                ],
            )),
            deprecated_desc(node_desc(
                "action.github_pr",
                self.id(),
                self.label(),
                NodeRole::Action,
                "GitHub PR Action (Legacy)",
                "Legacy combined PR action; prefer focused `github.pr.review`, `github.pr.comment`, or `github.pr.label`.",
                &[],
                SideEffectLevel::Mutating,
                DynamicPortsKind::None,
                vec![
                    wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                    param_in("operation", "Operation", TYPE_GITHUB_PR_OP, WidgetKind::EnumSelect, "PR write operation.", Some(json!("comment"))),
                    param_in("repo", "Repository", TYPE_TEXT, WidgetKind::Text, "Target `owner/repo`.", Some(json!(""))),
                    param_in("pr_number", "PR number", TYPE_NUMBER, WidgetKind::NumberStepper, "Target PR number.", None),
                    param_in("body", "Body", TYPE_TEXT, WidgetKind::Multiline, "Review or comment body.", Some(json!(""))),
                    param_in("comments", "Line comments", TYPE_JSON, WidgetKind::JsonEditor, "Optional structured review comments array.", Some(json!([]))),
                    policy_in("require_approval", "Require approval", TYPE_BOOL, WidgetKind::BoolToggle, "Pause in Waiting strip before writing to GitHub.", Some(json!(true))),
                ],
                vec![
                    out("out", "Out", TYPE_FLOW, "Activated on success."),
                    out("error", "Error", TYPE_FLOW, "Activated if `gh` fails."),
                    out("ok", "OK?", TYPE_BOOL, "True when the PR action succeeded."),
                    out("result", "Result", TYPE_JSON, "Action response metadata."),
                ],
            )),
        ];
        for d in descriptors {
            nodes.register(d);
        }
    }
}
