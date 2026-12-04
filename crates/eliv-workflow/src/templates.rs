//! Built-in starter workflow templates seeded idempotently on daemon startup.
//!
//! Each template ships as a valid ComfyUI-ready [`WorkflowGraph`] with safe defaults
//! (`require_approval: true` on external mutating nodes, `catch_up_latest: false` on schedules).

use crate::ir::{
    EdgeKind, GraphEdge, GraphNode, NodeGroup, NodeState, NodeUi, WORKFLOW_SCHEMA_VERSION,
    WorkflowGraph,
};
use serde_json::{Value, json};

#[derive(Debug, Clone)]
pub struct BuiltinTemplateSpec {
    pub id: &'static str,
    pub slug: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub graph: WorkflowGraph,
}

fn node(id: &str, kind: &str, label: &str, x: f64, y: f64, config: Value) -> GraphNode {
    GraphNode {
        id: id.to_string(),
        kind: kind.to_string(),
        label: label.to_string(),
        config,
        state: NodeState::Normal,
        pinned: false,
        collapsed: false,
        color: None,
        subgraph: None,
        ui: NodeUi {
            x,
            y,
            width: None,
            height: None,
        },
    }
}

fn edge(id: &str, kind: EdgeKind, from: &str, from_port: &str, to: &str, to_port: &str) -> GraphEdge {
    GraphEdge {
        id: id.to_string(),
        kind,
        from: from.to_string(),
        from_port: from_port.to_string(),
        to: to.to_string(),
        to_port: to_port.to_string(),
    }
}

/// Returns the 4 built-in starter templates.
pub fn builtin_templates() -> Vec<BuiltinTemplateSpec> {
    vec![
        triage_screenshots_template(),
        pr_review_gate_template(),
        test_failure_triage_template(),
        daily_agenda_template(),
    ]
}

fn triage_screenshots_template() -> BuiltinTemplateSpec {
    let graph = WorkflowGraph {
        schema_version: WORKFLOW_SCHEMA_VERSION,
        id: "builtin-triage-screenshots".to_string(),
        name: "Triage Screenshots -> Claude".to_string(),
        description: "Inspect screenshots or UI bug notes with a fast vision/API model, then hand off a prepped brief to an interactive Claude session.".to_string(),
        groups: vec![NodeGroup {
            id: "grp_triage".to_string(),
            title: "Triage Agent".to_string(),
            x: 330.0,
            y: 10.0,
            width: 630.0,
            height: 490.0,
            tone: Some("accent".to_string()),
            color: Some("#6366f1".to_string()),
            state: NodeState::Normal,
            pinned: false,
            bypassed: false,
        }],
        nodes: vec![
            node(
                "trig",
                "trigger.action",
                "Action Input",
                80.0,
                180.0,
                json!({
                    "prompt_label": "Paste screenshots and describe what looks wrong...",
                    "agent_callable": false
                }),
            ),
            node(
                "tool_fs",
                "tool.builtin",
                "Workspace FS",
                360.0,
                40.0,
                json!({
                    "tool": "fs.workspace",
                    "max_file_bytes": 65536
                }),
            ),
            node(
                "skill_triage",
                "skill.card",
                "UI Triage Playbook",
                360.0,
                380.0,
                json!({
                    "body": "Inspect attached screenshots and locate relevant source files in the workspace. Summarize the exact component paths, reproduction steps, and concrete fix brief. Choose exit port 'needs_fix' when code changes are required, or 'info_only' when no edit is needed.",
                    "file_path": ""
                }),
            ),
            node(
                "agent_triage",
                "agent",
                "Vision Triage",
                680.0,
                160.0,
                json!({
                    "runner": "direct_api",
                    "backend": "",
                    "model": "",
                    "context_mode": "workspace",
                    "instructions": "Triage the user's screenshots and notes:\n\n{{trig.notes}}\n\nInspect relevant workspace files and prepare a concise, actionable handoff brief.",
                    "outputs": [
                        {
                            "port": "needs_fix",
                            "label": "Needs Fix",
                            "description": "Code changes are needed; hand off to interactive session.",
                            "schema": {
                                "type": "object",
                                "required": ["title", "brief"],
                                "properties": {
                                    "title": { "type": "string" },
                                    "brief": { "type": "string" },
                                    "files": { "type": "array", "items": { "type": "string" } }
                                }
                            }
                        },
                        {
                            "port": "info_only",
                            "label": "Info Only",
                            "description": "Question or observation that needs no code edit.",
                            "schema": {
                                "type": "object",
                                "required": ["summary"],
                                "properties": {
                                    "summary": { "type": "string" }
                                }
                            }
                        }
                    ],
                    "max_turns": 12,
                    "timeout_secs": 180
                }),
            ),
            node(
                "handoff_claude",
                "session.handoff",
                "Handoff to Claude",
                1040.0,
                110.0,
                json!({
                    "harness": "claude",
                    "profile": "",
                    "project": "",
                    "title": "{{agent_triage.result.title}}",
                    "brief": "{{agent_triage.result.brief}}"
                }),
            ),
            node(
                "notify_info",
                "notify.eliv",
                "Triage Summary",
                1040.0,
                310.0,
                json!({
                    "title": "Screenshot triage complete",
                    "message": "{{agent_triage.result.summary}}",
                    "tone": "info"
                }),
            ),
        ],
        edges: vec![
            edge("e1", EdgeKind::Flow, "trig", "out", "agent_triage", "entry"),
            edge("e2", EdgeKind::Data, "trig", "files", "agent_triage", "files"),
            edge("e3", EdgeKind::Tool, "tool_fs", "tool", "agent_triage", "tools"),
            edge("e4", EdgeKind::Skill, "skill_triage", "skill", "agent_triage", "skills"),
            edge("e5", EdgeKind::Flow, "agent_triage", "needs_fix", "handoff_claude", "in"),
            edge("e6", EdgeKind::Data, "trig", "files", "handoff_claude", "files"),
            edge("e7", EdgeKind::Flow, "agent_triage", "info_only", "notify_info", "in"),
        ],
    };

    BuiltinTemplateSpec {
        id: "builtin-triage-screenshots",
        slug: "triage-screenshots",
        name: "Triage Screenshots -> Claude",
        description: "Analyze pasted screenshots and bug notes with a fast API model, then open an interactive Claude session with a prepped brief.",
        graph,
    }
}

fn pr_review_gate_template() -> BuiltinTemplateSpec {
    let graph = WorkflowGraph {
        schema_version: WORKFLOW_SCHEMA_VERSION,
        id: "builtin-pr-review-gate".to_string(),
        name: "PR Review Gate".to_string(),
        description: "Watch GitHub PRs, skip docs-only diffs at zero token cost, run an AI reviewer, and pause for 1-click approval before posting to GitHub.".to_string(),
        groups: vec![],
        nodes: vec![
            node(
                "trig_pr",
                "trigger.github_pr",
                "Watch GitHub PRs",
                60.0,
                200.0,
                json!({
                    "repo": "",
                    "base_branch": "",
                    "ignore_drafts": true,
                    "poll_interval_secs": 120,
                    "wake_burst_cap": 3
                }),
            ),
            node(
                "router_docs",
                "logic.router",
                "Filter Docs-Only",
                360.0,
                200.0,
                json!({
                    "branches": [
                        {
                            "port": "docs_only",
                            "expr": "len(trigger.files) > 0 && trigger.files.all(f => glob(f, \"**/*.md\"))"
                        }
                    ],
                    "default_port": "needs_review"
                }),
            ),
            node(
                "tool_gh",
                "tool.builtin",
                "GitHub PR Read",
                640.0,
                40.0,
                json!({
                    "tool": "gh.pr.read",
                    "max_file_bytes": 65536
                }),
            ),
            node(
                "tool_fs",
                "tool.builtin",
                "Workspace FS",
                640.0,
                380.0,
                json!({
                    "tool": "fs.workspace",
                    "max_file_bytes": 65536
                }),
            ),
            node(
                "agent_review",
                "agent",
                "PR Reviewer",
                940.0,
                180.0,
                json!({
                    "runner": "direct_api",
                    "backend": "",
                    "model": "",
                    "context_mode": "workspace",
                    "instructions": "Review PR #{{trig_pr.number}} ({{trig_pr.title}}). Inspect the diff via gh.pr.read and check correctness, edge cases, and regressions. Emit 'approve', 'request_changes', or 'escalate'.",
                    "outputs": [
                        {
                            "port": "approve",
                            "label": "Approve",
                            "schema": {
                                "type": "object",
                                "required": ["body"],
                                "properties": { "body": { "type": "string" } }
                            }
                        },
                        {
                            "port": "request_changes",
                            "label": "Request Changes",
                            "schema": {
                                "type": "object",
                                "required": ["body"],
                                "properties": {
                                    "body": { "type": "string" },
                                    "comments": { "type": "array" }
                                }
                            }
                        },
                        {
                            "port": "escalate",
                            "label": "Escalate",
                            "schema": {
                                "type": "object",
                                "required": ["brief"],
                                "properties": { "brief": { "type": "string" } }
                            }
                        }
                    ],
                    "max_turns": 16,
                    "timeout_secs": 240
                }),
            ),
            node(
                "gh_approve",
                "action.github_pr",
                "Post Approval",
                1300.0,
                60.0,
                json!({
                    "operation": "approve",
                    "repo": "{{trig_pr.payload.repo}}",
                    "pr_number": "{{trig_pr.number}}",
                    "body": "{{agent_review.result.body}}",
                    "require_approval": true
                }),
            ),
            node(
                "gh_changes",
                "action.github_pr",
                "Post Change Request",
                1300.0,
                220.0,
                json!({
                    "operation": "request_changes",
                    "repo": "{{trig_pr.payload.repo}}",
                    "pr_number": "{{trig_pr.number}}",
                    "body": "{{agent_review.result.body}}",
                    "require_approval": true
                }),
            ),
            node(
                "handoff_escalate",
                "session.handoff",
                "Escalate to Session",
                1300.0,
                380.0,
                json!({
                    "harness": "claude",
                    "title": "PR #{{trig_pr.number}} deep review",
                    "brief": "{{agent_review.result.brief}}"
                }),
            ),
            node(
                "notify_docs",
                "notify.eliv",
                "Skipped Docs PR",
                680.0,
                520.0,
                json!({
                    "title": "Docs-only PR skipped",
                    "message": "PR #{{trig_pr.number}} ({{trig_pr.title}}) only touches Markdown files.",
                    "tone": "info"
                }),
            ),
        ],
        edges: vec![
            edge("e1", EdgeKind::Flow, "trig_pr", "out", "router_docs", "in"),
            edge("e2", EdgeKind::Flow, "router_docs", "needs_review", "agent_review", "entry"),
            edge("e3", EdgeKind::Flow, "router_docs", "docs_only", "notify_docs", "in"),
            edge("e4", EdgeKind::Tool, "tool_gh", "tool", "agent_review", "tools"),
            edge("e5", EdgeKind::Tool, "tool_fs", "tool", "agent_review", "tools"),
            edge("e6", EdgeKind::Flow, "agent_review", "approve", "gh_approve", "in"),
            edge("e7", EdgeKind::Flow, "agent_review", "request_changes", "gh_changes", "in"),
            edge("e8", EdgeKind::Flow, "agent_review", "escalate", "handoff_escalate", "in"),
        ],
    };

    BuiltinTemplateSpec {
        id: "builtin-pr-review-gate",
        slug: "pr-review-gate",
        name: "PR Review Gate",
        description: "Watch GitHub PRs via gh GraphQL, filter docs-only PRs deterministically, review diffs with an AI agent, and gate GitHub posts behind 1-click approval.",
        graph,
    }
}

fn test_failure_triage_template() -> BuiltinTemplateSpec {
    let graph = WorkflowGraph {
        schema_version: WORKFLOW_SCHEMA_VERSION,
        id: "builtin-test-failure-triage".to_string(),
        name: "Test Failure Triage".to_string(),
        description: "Run a test command, notify on green, or triage failures with workspace and git read tools before handing off to an interactive session.".to_string(),
        groups: vec![],
        nodes: vec![
            node(
                "trig",
                "trigger.action",
                "Run Tests",
                80.0,
                200.0,
                json!({
                    "prompt_label": "Optional test command override or focus notes...",
                    "agent_callable": false
                }),
            ),
            node(
                "cmd_test",
                "action.command",
                "Execute Test Suite",
                360.0,
                200.0,
                json!({
                    "command": "cargo test --workspace",
                    "cwd": "",
                    "read_only": true,
                    "require_approval": false
                }),
            ),
            node(
                "notify_pass",
                "notify.eliv",
                "Tests Green",
                680.0,
                80.0,
                json!({
                    "title": "Test suite passed",
                    "message": "Command exited cleanly with code 0.",
                    "tone": "success"
                }),
            ),
            node(
                "tool_fs",
                "tool.builtin",
                "Workspace FS",
                680.0,
                340.0,
                json!({ "tool": "fs.workspace", "max_file_bytes": 65536 }),
            ),
            node(
                "tool_git",
                "tool.builtin",
                "Git Read",
                680.0,
                480.0,
                json!({ "tool": "git.read", "max_file_bytes": 65536 }),
            ),
            node(
                "agent_triage",
                "agent",
                "Root-Cause Triage",
                980.0,
                260.0,
                json!({
                    "runner": "direct_api",
                    "backend": "",
                    "model": "",
                    "context_mode": "workspace",
                    "instructions": "Analyze this test failure (exit {{cmd_test.exit_code}}):\n\n{{cmd_test.stdout}}\n\nUser notes: {{trig.notes}}\n\nInspect recent git changes and failing files, then emit 'handoff' with a concrete fix brief or 'flaky' if transient.",
                    "outputs": [
                        {
                            "port": "handoff",
                            "label": "Handoff Fix",
                            "schema": {
                                "type": "object",
                                "required": ["title", "brief"],
                                "properties": {
                                    "title": { "type": "string" },
                                    "brief": { "type": "string" }
                                }
                            }
                        },
                        {
                            "port": "flaky",
                            "label": "Flaky / Transient",
                            "schema": {
                                "type": "object",
                                "required": ["summary"],
                                "properties": { "summary": { "type": "string" } }
                            }
                        }
                    ],
                    "max_turns": 15,
                    "timeout_secs": 240
                }),
            ),
            node(
                "handoff_fix",
                "session.handoff",
                "Open Fix Session",
                1320.0,
                200.0,
                json!({
                    "harness": "claude",
                    "title": "{{agent_triage.result.title}}",
                    "brief": "{{agent_triage.result.brief}}"
                }),
            ),
            node(
                "notify_flaky",
                "notify.eliv",
                "Flaky Failure Note",
                1320.0,
                360.0,
                json!({
                    "title": "Likely transient test failure",
                    "message": "{{agent_triage.result.summary}}",
                    "tone": "warn"
                }),
            ),
        ],
        edges: vec![
            edge("e1", EdgeKind::Flow, "trig", "out", "cmd_test", "in"),
            edge("e2", EdgeKind::Flow, "cmd_test", "pass", "notify_pass", "in"),
            edge("e3", EdgeKind::Flow, "cmd_test", "fail", "agent_triage", "entry"),
            edge("e4", EdgeKind::Tool, "tool_fs", "tool", "agent_triage", "tools"),
            edge("e5", EdgeKind::Tool, "tool_git", "tool", "agent_triage", "tools"),
            edge("e6", EdgeKind::Flow, "agent_triage", "handoff", "handoff_fix", "in"),
            edge("e7", EdgeKind::Flow, "agent_triage", "flaky", "notify_flaky", "in"),
        ],
    };

    BuiltinTemplateSpec {
        id: "builtin-test-failure-triage",
        slug: "test-failure-triage",
        name: "Test Failure Triage",
        description: "Run your workspace test suite, notify immediately on green, or root-cause failures and open a prepped interactive fix session.",
        graph,
    }
}

fn daily_agenda_template() -> BuiltinTemplateSpec {
    let graph = WorkflowGraph {
        schema_version: WORKFLOW_SCHEMA_VERSION,
        id: "builtin-daily-agenda".to_string(),
        name: "Daily Agenda".to_string(),
        description: "Weekday morning briefing summarizing recent git activity and open pull requests into an ELIV notification.".to_string(),
        groups: vec![],
        nodes: vec![
            node(
                "trig_sched",
                "trigger.schedule",
                "Weekday Morning",
                80.0,
                180.0,
                json!({
                    "cron": "30 6 * * MON-FRI",
                    "catch_up_latest": false
                }),
            ),
            node(
                "tool_git",
                "tool.builtin",
                "Git Read",
                360.0,
                60.0,
                json!({ "tool": "git.read", "max_file_bytes": 65536 }),
            ),
            node(
                "tool_gh",
                "tool.builtin",
                "GitHub PR Read",
                360.0,
                320.0,
                json!({ "tool": "gh.pr.read", "max_file_bytes": 65536 }),
            ),
            node(
                "agent_agenda",
                "agent",
                "Agenda Summarizer",
                680.0,
                180.0,
                json!({
                    "runner": "direct_api",
                    "backend": "",
                    "model": "",
                    "context_mode": "workspace",
                    "instructions": "Review recent git log/status and open GitHub PRs for this project. Produce a tight bulleted daily agenda highlighting what needs attention first.",
                    "outputs": [
                        {
                            "port": "ready",
                            "label": "Agenda Ready",
                            "schema": {
                                "type": "object",
                                "required": ["title", "agenda"],
                                "properties": {
                                    "title": { "type": "string" },
                                    "agenda": { "type": "string" }
                                }
                            }
                        }
                    ],
                    "max_turns": 8,
                    "timeout_secs": 120
                }),
            ),
            node(
                "notify_agenda",
                "notify.eliv",
                "Post Daily Agenda",
                1020.0,
                180.0,
                json!({
                    "title": "{{agent_agenda.result.title}}",
                    "message": "{{agent_agenda.result.agenda}}",
                    "tone": "info"
                }),
            ),
        ],
        edges: vec![
            edge("e1", EdgeKind::Flow, "trig_sched", "out", "agent_agenda", "entry"),
            edge("e2", EdgeKind::Tool, "tool_git", "tool", "agent_agenda", "tools"),
            edge("e3", EdgeKind::Tool, "tool_gh", "tool", "agent_agenda", "tools"),
            edge("e4", EdgeKind::Flow, "agent_agenda", "ready", "notify_agenda", "in"),
        ],
    };

    BuiltinTemplateSpec {
        id: "builtin-daily-agenda",
        slug: "daily-agenda",
        name: "Daily Agenda",
        description: "Weekday morning briefing over git history and open pull requests delivered to ELIV notifications.",
        graph,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::NodeRegistry;
    use crate::types::TypeRegistry;
    use crate::validate::validate_graph;

    #[test]
    fn all_builtin_starter_templates_validate_cleanly() {
        let types = TypeRegistry::with_builtins();
        let nodes = NodeRegistry::with_builtins();
        let templates = builtin_templates();
        assert_eq!(templates.len(), 4);

        for tpl in templates {
            let issues = validate_graph(&tpl.graph, &types, &nodes);
            assert!(
                issues.is_empty(),
                "Built-in template '{}' failed validation: {issues:#?}",
                tpl.slug
            );
            let exported = tpl.graph.to_json_pretty().unwrap();
            let parsed = WorkflowGraph::from_json_str(&exported).unwrap();
            assert_eq!(parsed.id, tpl.graph.id);
        }
    }
}
