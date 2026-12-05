//! ELIV pack: `eliv.workspace.files`, `session.handoff`, and `notify.eliv`.

use super::WorkflowPack;
use crate::catalog::{
    DynamicPortsKind, NodeRegistry, NodeRole, SideEffectLevel, WidgetKind, node_desc, out,
    param_in, policy_in, wire_in,
};
use crate::types::{
    TYPE_ELIV_HARNESS, TYPE_ELIV_PROFILE, TYPE_ELIV_PROJECT, TYPE_FILES, TYPE_FLOW,
    TYPE_NOTIFY_TONE, TYPE_NUMBER, TYPE_TEXT, TYPE_TOOL,
};
use serde_json::json;

pub struct ElivPack;

impl WorkflowPack for ElivPack {
    fn id(&self) -> &'static str {
        "eliv"
    }

    fn label(&self) -> &'static str {
        "ELIV"
    }

    fn register_nodes(&self, nodes: &mut NodeRegistry) {
        let descriptors = vec![
            node_desc(
                "eliv.workspace.files",
                self.id(),
                self.label(),
                NodeRole::Tool,
                "Workspace Files",
                "Read-only workspace file listing, grep, and canonicalized file reads wired into an Agent.",
                &["Symlink-canonicalized reads constrained strictly to the bound project root."],
                SideEffectLevel::ReadOnly,
                DynamicPortsKind::None,
                vec![
                    policy_in("max_file_bytes", "Max file bytes", TYPE_NUMBER, WidgetKind::NumberStepper, "Maximum bytes returned per file read.", Some(json!(65536))),
                ],
                vec![out("tool", "Tool", TYPE_TOOL, "Capability wire for an Agent's `tools` port.")],
            ),
            node_desc(
                "session.handoff",
                self.id(),
                self.label(),
                NodeRole::Action,
                "Session Handoff",
                "Spawns an interactive first-party CLI session with a prepped brief and attachments.",
                &["Uses ELIV's official draft launch channel; never types into a PTY."],
                SideEffectLevel::Mutating,
                DynamicPortsKind::None,
                vec![
                    wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                    wire_in("files", "Files", TYPE_FILES, "Local attachment paths passed to the session.", false, false),
                    param_in("harness", "Harness", TYPE_ELIV_HARNESS, WidgetKind::DynamicEnum, "Target interactive harness.", Some(json!("claude"))),
                    param_in("profile", "Profile", TYPE_ELIV_PROFILE, WidgetKind::DynamicEnum, "Target profile override.", Some(json!(""))),
                    param_in("project", "Project", TYPE_ELIV_PROJECT, WidgetKind::DynamicEnum, "Target project override.", Some(json!(""))),
                    param_in("title", "Session title", TYPE_TEXT, WidgetKind::Text, "Initial session title.", Some(json!(""))),
                    param_in("brief", "Prompt brief", TYPE_TEXT, WidgetKind::Multiline, "Synthesized task brief sent as the session's first prompt.", Some(json!(""))),
                ],
                vec![
                    out("out", "Out", TYPE_FLOW, "Execution flow output."),
                    out("session_id", "Session ID", TYPE_TEXT, "Created interactive session ID."),
                ],
            ),
            node_desc(
                "notify.eliv",
                self.id(),
                self.label(),
                NodeRole::Action,
                "ELIV Notification",
                "Posts a native ELIV desktop toast and Run Inbox summary.",
                &[],
                SideEffectLevel::ReadOnly,
                DynamicPortsKind::None,
                vec![
                    wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                    param_in("title", "Title", TYPE_TEXT, WidgetKind::Text, "Notification title.", Some(json!("Workflow update"))),
                    param_in("message", "Message", TYPE_TEXT, WidgetKind::Multiline, "Notification body.", Some(json!(""))),
                    param_in("tone", "Tone", TYPE_NOTIFY_TONE, WidgetKind::EnumSelect, "Visual severity tone.", Some(json!("info"))),
                ],
                vec![out("out", "Out", TYPE_FLOW, "Execution flow output.")],
            ),
        ];
        for d in descriptors {
            nodes.register(d);
        }
    }
}
