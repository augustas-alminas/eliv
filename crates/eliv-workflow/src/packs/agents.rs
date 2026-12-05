//! Agents pack: `agent`, `skill.card`, and `tool.custom`.

use super::WorkflowPack;
use crate::catalog::{
    DynamicPortsKind, NodeRegistry, NodeRole, SideEffectLevel, WidgetKind, node_desc, out,
    param_in, policy_in, wire_in,
};
use crate::types::{
    TYPE_AGENT_CONTEXT_MODE, TYPE_AGENT_RUNNER, TYPE_BOOL, TYPE_ELIV_HARNESS, TYPE_ELIV_MODEL,
    TYPE_ELIV_PROFILE, TYPE_FILES, TYPE_FLOW, TYPE_JSON, TYPE_NUMBER, TYPE_SKILL, TYPE_TEXT,
    TYPE_TOOL,
};
use serde_json::json;

pub struct AgentsPack;

impl WorkflowPack for AgentsPack {
    fn id(&self) -> &'static str {
        "agents"
    }

    fn label(&self) -> &'static str {
        "Agents"
    }

    fn register_nodes(&self, nodes: &mut NodeRegistry) {
        let descriptors = vec![
            node_desc(
                "agent",
                self.id(),
                self.label(),
                NodeRole::Agent,
                "Agent",
                "AI agent step (Direct API, Local PTY worker, or Managed Cloud Agent) with named Exit Ports.",
                &[
                    "Receives least-privilege tools via `tools` wires and playbooks via `skills` wires.",
                    "Finishes by emitting a schema-validated payload on one named Exit Port.",
                ],
                SideEffectLevel::ReadOnly,
                DynamicPortsKind::AgentExitPorts,
                vec![
                    wire_in("entry", "Entry", TYPE_FLOW, "Incoming execution spine.", true, true),
                    wire_in("tools", "Tools", TYPE_TOOL, "Wired tool capabilities granted to this agent.", true, false),
                    wire_in("skills", "Skills", TYPE_SKILL, "Wired skill/playbook cards injected into context.", true, false),
                    wire_in("files", "Files", TYPE_FILES, "Optional file/image attachments.", false, false),
                    param_in("runner", "Runner", TYPE_AGENT_RUNNER, WidgetKind::EnumSelect, "Execution runtime (`direct_api`, `local_pty`, or `managed_agent`).", Some(json!("direct_api"))),
                    param_in("backend", "API backend", TYPE_TEXT, WidgetKind::Text, "Configured API backend name (for `direct_api` or `managed_agent`).", Some(json!(""))),
                    param_in("model", "Model", TYPE_ELIV_MODEL, WidgetKind::DynamicEnum, "Model identifier override.", Some(json!(""))),
                    param_in("harness", "Local harness", TYPE_ELIV_HARNESS, WidgetKind::DynamicEnum, "CLI harness (for `local_pty`).", Some(json!("pi"))),
                    param_in("profile", "Local profile", TYPE_ELIV_PROFILE, WidgetKind::DynamicEnum, "Configured ELIV profile (for `local_pty`).", Some(json!(""))),
                    param_in("workspace_dir", "Workspace dir", TYPE_TEXT, WidgetKind::Text, "Optional workspace directory override (e.g. wired from `git.worktree.path`).", Some(json!(""))),
                    param_in("context_mode", "Context mode", TYPE_AGENT_CONTEXT_MODE, WidgetKind::EnumSelect, "Include workspace summary or instructions only.", Some(json!("workspace"))),
                    param_in("instructions", "Instructions", TYPE_TEXT, WidgetKind::Multiline, "Task instructions (supports `{{node.field}}` templating).", Some(json!(""))),
                    param_in("outputs", "Exit ports", TYPE_JSON, WidgetKind::OutputPorts, "Named structured exit ports with JSON Schemas.", Some(json!([{"port": "done", "label": "Done"}]))),
                    policy_in("max_turns", "Max turns", TYPE_NUMBER, WidgetKind::NumberStepper, "Maximum tool-loop turns (0 = unlimited).", Some(json!(25))),
                    policy_in("timeout_secs", "Timeout (s)", TYPE_NUMBER, WidgetKind::NumberStepper, "Step timeout in seconds (0 = unlimited).", Some(json!(300))),
                ],
                vec![
                    out("result", "Result", TYPE_JSON, "Structured JSON payload emitted on the chosen Exit Port."),
                    out("text", "Summary", TYPE_TEXT, "Plain-text summary of the agent result."),
                ],
            ),
            node_desc(
                "skill.card",
                self.id(),
                self.label(),
                NodeRole::Tool,
                "Skill / Playbook",
                "Reusable rubric, checklist, or workspace Markdown skill injected into an Agent.",
                &[],
                SideEffectLevel::ReadOnly,
                DynamicPortsKind::None,
                vec![
                    param_in("body", "Instructions", TYPE_TEXT, WidgetKind::Multiline, "Inline Markdown instructions.", Some(json!(""))),
                    param_in("file_path", "Workspace file", TYPE_TEXT, WidgetKind::Text, "Optional workspace-relative Markdown path.", Some(json!(""))),
                ],
                vec![out("skill", "Skill", TYPE_SKILL, "Skill wire to connect to an Agent's `skills` port.")],
            ),
            node_desc(
                "tool.custom",
                self.id(),
                self.label(),
                NodeRole::Tool,
                "Custom Tool",
                "User-defined declarative command or HTTP tool wired into an Agent's `tools` port.",
                &["Mutating custom tools default to pausing for human approval before execution."],
                SideEffectLevel::ReadOnly,
                DynamicPortsKind::None,
                vec![
                    param_in("tool_name", "Tool name", TYPE_TEXT, WidgetKind::Text, "Name of a saved custom tool or inline tool.", Some(json!(""))),
                    param_in("description", "Description", TYPE_TEXT, WidgetKind::Text, "Description exposed to the model.", Some(json!(""))),
                    param_in("input_schema", "Input JSON Schema", TYPE_JSON, WidgetKind::JsonEditor, "JSON Schema for tool arguments.", Some(json!({"type": "object"}))),
                    policy_in("read_only", "Read-only", TYPE_BOOL, WidgetKind::BoolToggle, "Whether this tool makes no external mutations.", Some(json!(true))),
                    policy_in("require_approval", "Require approval", TYPE_BOOL, WidgetKind::BoolToggle, "Pause in Waiting strip before invoking this tool.", Some(json!(true))),
                ],
                vec![out("tool", "Tool", TYPE_TOOL, "Capability wire to connect to an Agent's `tools` port.")],
            ),
        ];
        for d in descriptors {
            nodes.register(d);
        }
    }
}
