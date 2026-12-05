//! Git pack: `git.read` and `git.worktree`.

use super::WorkflowPack;
use crate::catalog::{
    DynamicPortsKind, NodeRegistry, NodeRole, SideEffectLevel, WidgetKind, node_desc, out,
    param_in, policy_in, wire_in,
};
use crate::types::{TYPE_BOOL, TYPE_FLOW, TYPE_NUMBER, TYPE_TEXT, TYPE_TOOL};
use serde_json::json;

pub struct GitPack;

impl WorkflowPack for GitPack {
    fn id(&self) -> &'static str {
        "git"
    }

    fn label(&self) -> &'static str {
        "Git"
    }

    fn register_nodes(&self, nodes: &mut NodeRegistry) {
        let descriptors = vec![
            node_desc(
                "git.read",
                self.id(),
                self.label(),
                NodeRole::Tool,
                "Git Read",
                "Lock-free read-only git status, diff, and log tool (`--no-optional-locks`) wired into an Agent.",
                &["Never holds `.git/index.lock`; safe on large repositories."],
                SideEffectLevel::ReadOnly,
                DynamicPortsKind::None,
                vec![policy_in(
                    "max_file_bytes",
                    "Max output bytes",
                    TYPE_NUMBER,
                    WidgetKind::NumberStepper,
                    "Maximum bytes returned per git read.",
                    Some(json!(65536)),
                )],
                vec![out(
                    "tool",
                    "Tool",
                    TYPE_TOOL,
                    "Capability wire for an Agent's `tools` port.",
                )],
            ),
            node_desc(
                "git.worktree",
                self.id(),
                self.label(),
                NodeRole::Read,
                "Scratch Worktree",
                "Checks out a commit or PR head into an isolated detached git worktree with guaranteed cleanup.",
                &[
                    "Never modifies the project's active working tree or branches (`git worktree add --detach`).",
                    "Wire `path` into `action.command.cwd` or `agent.workspace_dir` to test or review a PR commit directly.",
                    "Automatically removed and pruned when the run completes, fails, cancels, or after daemon restart.",
                ],
                SideEffectLevel::ReadOnly,
                DynamicPortsKind::None,
                vec![
                    wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                    param_in(
                        "git_ref",
                        "Commit / ref",
                        TYPE_TEXT,
                        WidgetKind::Text,
                        "Commit SHA, branch, or ref to check out detached (blank uses PR head or `HEAD`).",
                        Some(json!("")),
                    ),
                    param_in(
                        "pr_number",
                        "PR #",
                        TYPE_NUMBER,
                        WidgetKind::NumberStepper,
                        "Optional GitHub PR number to fetch (`pull/<n>/head`) if the commit is not local.",
                        Some(json!(0)),
                    ),
                    param_in(
                        "repo",
                        "Repository",
                        TYPE_TEXT,
                        WidgetKind::Text,
                        "Optional subfolder or `owner/repo` inside a wrapper workspace (blank uses project root).",
                        Some(json!("")),
                    ),
                    param_in(
                        "remote",
                        "Remote",
                        TYPE_TEXT,
                        WidgetKind::Text,
                        "Git remote used when fetching missing refs or PR heads.",
                        Some(json!("origin")),
                    ),
                    policy_in(
                        "fetch_if_missing",
                        "Fetch if missing",
                        TYPE_BOOL,
                        WidgetKind::BoolToggle,
                        "Allow `git fetch --no-tags` when the target commit or PR head is not yet local.",
                        Some(json!(true)),
                    ),
                    policy_in(
                        "keep_on_failure",
                        "Keep on failure",
                        TYPE_BOOL,
                        WidgetKind::BoolToggle,
                        "Preserve the scratch worktree if the run fails (for local debugging; swept after 24h).",
                        Some(json!(false)),
                    ),
                ],
                vec![
                    out("out", "Out", TYPE_FLOW, "Activated once the detached scratch worktree is ready."),
                    out("error", "Error", TYPE_FLOW, "Activated if git fetch or worktree checkout fails."),
                    out("path", "Worktree path", TYPE_TEXT, "Absolute path to the isolated detached worktree."),
                    out("commit", "Commit SHA", TYPE_TEXT, "Resolved 40-character commit SHA checked out."),
                    out("repo_root", "Repo root", TYPE_TEXT, "Source git repository root."),
                    out("cleanup_registered", "Auto-cleanup?", TYPE_BOOL, "True once registered for guaranteed teardown."),
                ],
            ),
        ];
        for d in descriptors {
            nodes.register(d);
        }
    }
}
