//! Schema-driven `NodeRegistry` (`NodeDescriptor`) exposed via `GET /api/workflows/catalog`.
//!
//! Every built-in node (and any future extension node `ext.<id>.*`) declares its metadata,
//! typed inputs with explicit `wire_only | widget_or_wire | policy_static` modes, typed outputs,
//! and side-effect level so UIs render any node generically without per-node hardcoding.

use crate::types::{
    TYPE_AGENT_CONTEXT_MODE, TYPE_AGENT_RUNNER, TYPE_BOOL, TYPE_BUILTIN_TOOL, TYPE_ELIV_HARNESS,
    TYPE_ELIV_MODEL, TYPE_ELIV_PROFILE, TYPE_ELIV_PROJECT, TYPE_FILES, TYPE_FLOW,
    TYPE_GITHUB_PR_OP, TYPE_HTTP_METHOD, TYPE_JSON, TYPE_NOTIFY_TONE, TYPE_NUMBER, TYPE_SKILL,
    TYPE_TEXT, TYPE_TOOL, TypeDescriptor, TypeRegistry,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Controls whether a node parameter is a pure port, a ComfyUI-style hybrid widget/wire input,
/// or a non-wirable security/governance policy field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputMode {
    /// Pure graph socket (`in`/`entry`, `tools`, `skills`, `files`, `cond`); always visible.
    WireOnly,
    /// Inline widget with a left-edge socket hidden at rest and revealed on hover, drag, or wire.
    WidgetOrWire,
    /// Security or governance control (`require_approval`, `agent_callable`, caps); never wirable.
    PolicyStatic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetKind {
    Text,
    Multiline,
    NumberStepper,
    BoolToggle,
    EnumSelect,
    DynamicEnum,
    FilesList,
    JsonEditor,
    RuleList,
    KeyValue,
    OutputPorts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SideEffectLevel {
    Pure,
    ReadOnly,
    Mutating,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DynamicPortsKind {
    #[default]
    None,
    RouterBranches,
    AgentExitPorts,
    SubgraphBoundary,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InputSpec {
    pub id: String,
    pub label: String,
    pub type_id: String,
    pub mode: InputMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widget: Option<WidgetKind>,
    pub doc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(default)]
    pub multi: bool,
    #[serde(default)]
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputSpec {
    pub id: String,
    pub label: String,
    pub type_id: String,
    pub doc: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeDescriptor {
    pub kind: String,
    pub category: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subcategory: Option<String>,
    pub label: String,
    pub description: String,
    #[serde(default)]
    pub doc_bullets: Vec<String>,
    pub side_effect_level: SideEffectLevel,
    #[serde(default)]
    pub dynamic_outputs: DynamicPortsKind,
    #[serde(default)]
    pub inputs: Vec<InputSpec>,
    #[serde(default)]
    pub outputs: Vec<OutputSpec>,
}

/// Complete catalog snapshot returned by `GET /api/workflows/catalog`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowCatalogSnapshot {
    pub schema_version: u32,
    pub types: Vec<TypeDescriptor>,
    pub nodes: Vec<NodeDescriptor>,
}

#[derive(Debug, Clone, Default)]
pub struct NodeRegistry {
    nodes: BTreeMap<String, NodeDescriptor>,
}

impl NodeRegistry {
    pub fn with_builtins() -> Self {
        let mut reg = Self::default();
        for desc in builtin_descriptors() {
            reg.nodes.insert(desc.kind.clone(), desc);
        }
        reg
    }

    pub fn register(&mut self, desc: NodeDescriptor) {
        self.nodes.insert(desc.kind.clone(), desc);
    }

    pub fn get(&self, kind: &str) -> Option<&NodeDescriptor> {
        self.nodes.get(kind)
    }

    pub fn list(&self) -> Vec<NodeDescriptor> {
        self.nodes.values().cloned().collect()
    }

    pub fn snapshot(&self, types: &TypeRegistry) -> WorkflowCatalogSnapshot {
        WorkflowCatalogSnapshot {
            schema_version: 1,
            types: types.list(),
            nodes: self.list(),
        }
    }
}

fn wire_in(id: &str, label: &str, type_id: &str, doc: &str, multi: bool, required: bool) -> InputSpec {
    InputSpec {
        id: id.to_string(),
        label: label.to_string(),
        type_id: type_id.to_string(),
        mode: InputMode::WireOnly,
        widget: None,
        doc: doc.to_string(),
        default: None,
        multi,
        required,
    }
}

fn param_in(
    id: &str,
    label: &str,
    type_id: &str,
    widget: WidgetKind,
    doc: &str,
    default: Option<Value>,
) -> InputSpec {
    InputSpec {
        id: id.to_string(),
        label: label.to_string(),
        type_id: type_id.to_string(),
        mode: InputMode::WidgetOrWire,
        widget: Some(widget),
        doc: doc.to_string(),
        default,
        multi: false,
        required: false,
    }
}

fn policy_in(
    id: &str,
    label: &str,
    type_id: &str,
    widget: WidgetKind,
    doc: &str,
    default: Option<Value>,
) -> InputSpec {
    InputSpec {
        id: id.to_string(),
        label: label.to_string(),
        type_id: type_id.to_string(),
        mode: InputMode::PolicyStatic,
        widget: Some(widget),
        doc: doc.to_string(),
        default,
        multi: false,
        required: false,
    }
}

fn out(id: &str, label: &str, type_id: &str, doc: &str) -> OutputSpec {
    OutputSpec {
        id: id.to_string(),
        label: label.to_string(),
        type_id: type_id.to_string(),
        doc: doc.to_string(),
    }
}

fn builtin_descriptors() -> Vec<NodeDescriptor> {
    vec![
        // --- Triggers & Inputs ---
        NodeDescriptor {
            kind: "trigger.action".to_string(),
            category: "Triggers".to_string(),
            subcategory: Some("On-demand".to_string()),
            label: "Action Input".to_string(),
            description: "On-demand workflow invocation with optional text notes, screenshots/files, and fields.".to_string(),
            doc_bullets: vec![
                "Invoked from Run Action, pinned Project Actions, or Command Palette.".to_string(),
                "Supports multimodal attachments (images/files) stored per run.".to_string(),
            ],
            side_effect_level: SideEffectLevel::Pure,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![
                param_in("prompt_label", "Prompt label", TYPE_TEXT, WidgetKind::Text, "Placeholder label in Action launcher.", Some(json!("Describe the task..."))),
                policy_in("agent_callable", "Agent callable", TYPE_BOOL, WidgetKind::BoolToggle, "Allow agents to invoke this action via `eliv workflow run`.", Some(json!(false))),
            ],
            outputs: vec![
                out("out", "Out", TYPE_FLOW, "Execution flow output."),
                out("notes", "Notes", TYPE_TEXT, "User-entered prompt or notes."),
                out("files", "Files", TYPE_FILES, "Attached screenshot or file paths."),
                out("payload", "Payload", TYPE_JSON, "Full trigger JSON payload."),
            ],
        },
        NodeDescriptor {
            kind: "trigger.schedule".to_string(),
            category: "Triggers".to_string(),
            subcategory: Some("Automated".to_string()),
            label: "Schedule".to_string(),
            description: "Fires on a cron schedule or interval with desktop wake safety.".to_string(),
            doc_bullets: vec![
                "Skips missed fires after sleep unless catch-up is explicitly enabled.".to_string(),
            ],
            side_effect_level: SideEffectLevel::Pure,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![
                param_in("cron", "Cron expression", TYPE_TEXT, WidgetKind::Text, "Cron schedule (e.g. `30 6 * * MON-FRI`).", Some(json!("30 6 * * MON-FRI"))),
                policy_in("catch_up_latest", "Catch up latest", TYPE_BOOL, WidgetKind::BoolToggle, "Fire at most one catch-up run after sleep.", Some(json!(false))),
            ],
            outputs: vec![
                out("out", "Out", TYPE_FLOW, "Execution flow output."),
                out("payload", "Tick info", TYPE_JSON, "Scheduled timestamp and run metadata."),
            ],
        },
        NodeDescriptor {
            kind: "trigger.github_pr".to_string(),
            category: "Triggers".to_string(),
            subcategory: Some("Automated".to_string()),
            label: "Watch GitHub PRs".to_string(),
            description: "Polls GitHub pull requests via `gh` GraphQL, deduped by PR head SHA.".to_string(),
            doc_bullets: vec![
                "Emits metadata and changed paths for zero-token deterministic filtering.".to_string(),
                "Reuses the user's `gh` CLI login; never stores a GitHub PAT.".to_string(),
            ],
            side_effect_level: SideEffectLevel::ReadOnly,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![
                param_in("repo", "Repository", TYPE_TEXT, WidgetKind::Text, "Optional `owner/repo` override (defaults to project remote).", Some(json!(""))),
                param_in("base_branch", "Base branch", TYPE_TEXT, WidgetKind::Text, "Optional target base branch filter.", Some(json!(""))),
                param_in("ignore_drafts", "Ignore drafts", TYPE_BOOL, WidgetKind::BoolToggle, "Skip draft pull requests.", Some(json!(true))),
                param_in("poll_interval_secs", "Poll interval (s)", TYPE_NUMBER, WidgetKind::NumberStepper, "Seconds between GraphQL polls.", Some(json!(120))),
                policy_in("wake_burst_cap", "Wake burst cap", TYPE_NUMBER, WidgetKind::NumberStepper, "Max queued PRs per poll after sleep (0 = unlimited).", Some(json!(3))),
            ],
            outputs: vec![
                out("out", "Out", TYPE_FLOW, "Execution flow output."),
                out("number", "PR #", TYPE_NUMBER, "Pull request number."),
                out("title", "Title", TYPE_TEXT, "Pull request title."),
                out("files", "Changed files", TYPE_FILES, "List of changed file paths."),
                out("payload", "PR metadata", TYPE_JSON, "Full pull request metadata JSON."),
            ],
        },
        NodeDescriptor {
            kind: "trigger.poll_command".to_string(),
            category: "Triggers".to_string(),
            subcategory: Some("Automated".to_string()),
            label: "Command Poller".to_string(),
            description: "Polls a command returning JSON items and triggers once per unseen dedup key.".to_string(),
            doc_bullets: vec![
                "Supports GitLab (`glab`), Linear, CI trackers, or custom local scripts.".to_string(),
            ],
            side_effect_level: SideEffectLevel::ReadOnly,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![
                param_in("command", "Command", TYPE_TEXT, WidgetKind::Multiline, "Command printing a JSON array or object.", Some(json!(""))),
                param_in("dedup_key", "Dedup key path", TYPE_TEXT, WidgetKind::Text, "Dot-path inside each JSON item used for deduplication.", Some(json!("id"))),
                param_in("poll_interval_secs", "Poll interval (s)", TYPE_NUMBER, WidgetKind::NumberStepper, "Polling interval in seconds.", Some(json!(300))),
                policy_in("wake_burst_cap", "Wake burst cap", TYPE_NUMBER, WidgetKind::NumberStepper, "Max queued items per poll (0 = unlimited).", Some(json!(3))),
            ],
            outputs: vec![
                out("out", "Out", TYPE_FLOW, "Execution flow output."),
                out("payload", "Item", TYPE_JSON, "Unseen item JSON payload."),
            ],
        },

        // --- Primitives ---
        NodeDescriptor {
            kind: "primitive.text".to_string(),
            category: "Primitives".to_string(),
            subcategory: None,
            label: "Text".to_string(),
            description: "Typed text literal wirable into any compatible text or enum input.".to_string(),
            doc_bullets: vec![],
            side_effect_level: SideEffectLevel::Pure,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![param_in("value", "Value", TYPE_TEXT, WidgetKind::Multiline, "Text value.", Some(json!("")))],
            outputs: vec![out("value", "Text", TYPE_TEXT, "Text value output.")],
        },
        NodeDescriptor {
            kind: "primitive.number".to_string(),
            category: "Primitives".to_string(),
            subcategory: None,
            label: "Number".to_string(),
            description: "Typed numeric literal.".to_string(),
            doc_bullets: vec![],
            side_effect_level: SideEffectLevel::Pure,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![param_in("value", "Value", TYPE_NUMBER, WidgetKind::NumberStepper, "Numeric value.", Some(json!(0)))],
            outputs: vec![out("value", "Number", TYPE_NUMBER, "Numeric output.")],
        },
        NodeDescriptor {
            kind: "primitive.bool".to_string(),
            category: "Primitives".to_string(),
            subcategory: None,
            label: "Boolean".to_string(),
            description: "Typed boolean toggle literal.".to_string(),
            doc_bullets: vec![],
            side_effect_level: SideEffectLevel::Pure,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![param_in("value", "Value", TYPE_BOOL, WidgetKind::BoolToggle, "Boolean value.", Some(json!(false)))],
            outputs: vec![out("value", "Bool", TYPE_BOOL, "Boolean output.")],
        },
        NodeDescriptor {
            kind: "primitive.files".to_string(),
            category: "Primitives".to_string(),
            subcategory: None,
            label: "Files".to_string(),
            description: "List of workspace or attachment file paths.".to_string(),
            doc_bullets: vec![],
            side_effect_level: SideEffectLevel::Pure,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![param_in("value", "Files", TYPE_FILES, WidgetKind::FilesList, "File path list.", Some(json!([])))],
            outputs: vec![out("value", "Files", TYPE_FILES, "File paths output.")],
        },
        NodeDescriptor {
            kind: "primitive.json".to_string(),
            category: "Primitives".to_string(),
            subcategory: None,
            label: "JSON".to_string(),
            description: "Typed JSON object or array literal.".to_string(),
            doc_bullets: vec![],
            side_effect_level: SideEffectLevel::Pure,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![param_in("value", "JSON", TYPE_JSON, WidgetKind::JsonEditor, "Structured JSON literal.", Some(json!({})))],
            outputs: vec![out("value", "JSON", TYPE_JSON, "JSON value output.")],
        },

        // --- Logic & Data ---
        NodeDescriptor {
            kind: "logic.router".to_string(),
            category: "Logic".to_string(),
            subcategory: Some("Branching".to_string()),
            label: "Expression Router".to_string(),
            description: "Routes execution to named output ports using safe sandboxed boolean expressions.".to_string(),
            doc_bullets: vec![
                "Evaluates `branches` in order and activates the first matching port (or `default_port`).".to_string(),
                "Supports `glob()`, `.any()`, `.all()`, `in`, `len()`, and boolean comparisons.".to_string(),
            ],
            side_effect_level: SideEffectLevel::Pure,
            dynamic_outputs: DynamicPortsKind::RouterBranches,
            inputs: vec![
                wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                wire_in("data", "Data", TYPE_JSON, "Optional extra JSON context exposed as `input`.", false, false),
                param_in("branches", "Branch rules", TYPE_JSON, WidgetKind::RuleList, "Ordered `{ port, expr }` rules.", Some(json!([]))),
                param_in("default_port", "Default port", TYPE_TEXT, WidgetKind::Text, "Fallback port when no branch rule matches.", Some(json!("default"))),
            ],
            outputs: vec![
                out("matched_port", "Matched port", TYPE_TEXT, "Name of the chosen output port."),
            ],
        },
        NodeDescriptor {
            kind: "logic.if_bool".to_string(),
            category: "Logic".to_string(),
            subcategory: Some("Branching".to_string()),
            label: "If Boolean".to_string(),
            description: "Deterministic true/false branch driven by a boolean wire or toggle.".to_string(),
            doc_bullets: vec![],
            side_effect_level: SideEffectLevel::Pure,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![
                wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                param_in("cond", "Condition", TYPE_BOOL, WidgetKind::BoolToggle, "Boolean condition to branch on.", Some(json!(true))),
            ],
            outputs: vec![
                out("true", "True", TYPE_FLOW, "Activated when condition is true."),
                out("false", "False", TYPE_FLOW, "Activated when condition is false."),
            ],
        },
        NodeDescriptor {
            kind: "logic.transform".to_string(),
            category: "Logic".to_string(),
            subcategory: Some("Data".to_string()),
            label: "Transform".to_string(),
            description: "Deterministic Mustache template and JSON mapping with zero token cost.".to_string(),
            doc_bullets: vec![],
            side_effect_level: SideEffectLevel::Pure,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![
                wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, false),
                wire_in("data", "Input", TYPE_JSON, "Upstream JSON value available as `input`.", false, false),
                param_in("template", "Template", TYPE_TEXT, WidgetKind::Multiline, "Mustache template string (`{{node.field}}`).", Some(json!(""))),
                param_in("json_template", "JSON mapping", TYPE_JSON, WidgetKind::JsonEditor, "Optional structured JSON output template.", None),
            ],
            outputs: vec![
                out("out", "Out", TYPE_FLOW, "Execution flow output."),
                out("text", "Text", TYPE_TEXT, "Rendered text output."),
                out("json", "JSON", TYPE_JSON, "Rendered JSON output."),
            ],
        },

        // --- Capabilities ---
        NodeDescriptor {
            kind: "tool.builtin".to_string(),
            category: "Capabilities".to_string(),
            subcategory: Some("Tools".to_string()),
            label: "Built-in Tool".to_string(),
            description: "Least-privilege read-only Rust workspace tool wired into an Agent's `tools` port.".to_string(),
            doc_bullets: vec![
                "Zero-checkout safe: symlink-canonicalized reads and `--no-optional-locks` git probes.".to_string(),
            ],
            side_effect_level: SideEffectLevel::ReadOnly,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![
                param_in("tool", "Tool", TYPE_BUILTIN_TOOL, WidgetKind::EnumSelect, "Built-in read-only workspace tool.", Some(json!("fs.workspace"))),
                policy_in("max_file_bytes", "Max file bytes", TYPE_NUMBER, WidgetKind::NumberStepper, "Maximum bytes returned per file read.", Some(json!(65536))),
            ],
            outputs: vec![out("tool", "Tool", TYPE_TOOL, "Capability wire to connect to an Agent's `tools` port.")],
        },
        NodeDescriptor {
            kind: "tool.custom".to_string(),
            category: "Capabilities".to_string(),
            subcategory: Some("Tools".to_string()),
            label: "Custom Tool".to_string(),
            description: "User-defined declarative command or HTTP tool wired into an Agent's `tools` port.".to_string(),
            doc_bullets: vec![
                "Mutating custom tools default to pausing for human approval before execution.".to_string(),
            ],
            side_effect_level: SideEffectLevel::ReadOnly,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![
                param_in("tool_name", "Tool name", TYPE_TEXT, WidgetKind::Text, "Name of a saved custom tool or inline tool.", Some(json!(""))),
                param_in("description", "Description", TYPE_TEXT, WidgetKind::Text, "Description exposed to the model.", Some(json!(""))),
                param_in("input_schema", "Input JSON Schema", TYPE_JSON, WidgetKind::JsonEditor, "JSON Schema for tool arguments.", Some(json!({"type": "object"}))),
                policy_in("read_only", "Read-only", TYPE_BOOL, WidgetKind::BoolToggle, "Whether this tool makes no external mutations.", Some(json!(true))),
                policy_in("require_approval", "Require approval", TYPE_BOOL, WidgetKind::BoolToggle, "Pause in Waiting strip before invoking this tool.", Some(json!(true))),
            ],
            outputs: vec![out("tool", "Tool", TYPE_TOOL, "Capability wire to connect to an Agent's `tools` port.")],
        },
        NodeDescriptor {
            kind: "skill.card".to_string(),
            category: "Capabilities".to_string(),
            subcategory: Some("Skills".to_string()),
            label: "Skill / Playbook".to_string(),
            description: "Reusable rubric, checklist, or workspace Markdown skill injected into an Agent.".to_string(),
            doc_bullets: vec![],
            side_effect_level: SideEffectLevel::ReadOnly,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![
                param_in("body", "Instructions", TYPE_TEXT, WidgetKind::Multiline, "Inline Markdown instructions.", Some(json!(""))),
                param_in("file_path", "Workspace file", TYPE_TEXT, WidgetKind::Text, "Optional workspace-relative Markdown path.", Some(json!(""))),
            ],
            outputs: vec![out("skill", "Skill", TYPE_SKILL, "Skill wire to connect to an Agent's `skills` port.")],
        },

        // --- Agents ---
        NodeDescriptor {
            kind: "agent".to_string(),
            category: "Agents".to_string(),
            subcategory: None,
            label: "Agent".to_string(),
            description: "AI agent step (Direct API tool loop or watchable Local PTY worker) with named structured Exit Ports.".to_string(),
            doc_bullets: vec![
                "Receives least-privilege tools via `tools` wires and playbooks via `skills` wires.".to_string(),
                "Finishes by emitting a schema-validated payload on one named Exit Port.".to_string(),
            ],
            side_effect_level: SideEffectLevel::ReadOnly,
            dynamic_outputs: DynamicPortsKind::AgentExitPorts,
            inputs: vec![
                wire_in("entry", "Entry", TYPE_FLOW, "Incoming execution spine.", true, true),
                wire_in("tools", "Tools", TYPE_TOOL, "Wired tool capabilities granted to this agent.", true, false),
                wire_in("skills", "Skills", TYPE_SKILL, "Wired skill/playbook cards injected into context.", true, false),
                wire_in("files", "Files", TYPE_FILES, "Optional file/image attachments.", false, false),
                param_in("runner", "Runner", TYPE_AGENT_RUNNER, WidgetKind::EnumSelect, "Execution runtime (`direct_api` or `local_pty`).", Some(json!("direct_api"))),
                param_in("backend", "API backend", TYPE_TEXT, WidgetKind::Text, "Configured API backend name (for `direct_api`).", Some(json!(""))),
                param_in("model", "Model", TYPE_ELIV_MODEL, WidgetKind::DynamicEnum, "Model identifier override.", Some(json!(""))),
                param_in("harness", "Local harness", TYPE_ELIV_HARNESS, WidgetKind::DynamicEnum, "CLI harness (for `local_pty`).", Some(json!("pi"))),
                param_in("profile", "Local profile", TYPE_ELIV_PROFILE, WidgetKind::DynamicEnum, "Configured ELIV profile (for `local_pty`).", Some(json!(""))),
                param_in("context_mode", "Context mode", TYPE_AGENT_CONTEXT_MODE, WidgetKind::EnumSelect, "Include workspace summary or instructions only.", Some(json!("workspace"))),
                param_in("instructions", "Instructions", TYPE_TEXT, WidgetKind::Multiline, "Task instructions (supports `{{node.field}}` templating).", Some(json!(""))),
                param_in("outputs", "Exit ports", TYPE_JSON, WidgetKind::OutputPorts, "Named structured exit ports with JSON Schemas.", Some(json!([{"port": "done", "label": "Done"}]))),
                policy_in("max_turns", "Max turns", TYPE_NUMBER, WidgetKind::NumberStepper, "Maximum tool-loop turns (0 = unlimited).", Some(json!(25))),
                policy_in("timeout_secs", "Timeout (s)", TYPE_NUMBER, WidgetKind::NumberStepper, "Step timeout in seconds (0 = unlimited).", Some(json!(300))),
            ],
            outputs: vec![
                out("result", "Result", TYPE_JSON, "Structured JSON payload emitted on the chosen Exit Port."),
                out("text", "Summary", TYPE_TEXT, "Plain-text summary of the agent result."),
            ],
        },

        // --- Handoff, Gates & Outputs ---
        NodeDescriptor {
            kind: "session.handoff".to_string(),
            category: "Outputs".to_string(),
            subcategory: Some("ELIV".to_string()),
            label: "Session Handoff".to_string(),
            description: "Spawns a top-level interactive first-party CLI session with a prepped brief and attachments.".to_string(),
            doc_bullets: vec![
                "Uses ELIV's official draft launch channel; never types into a PTY.".to_string(),
            ],
            side_effect_level: SideEffectLevel::Mutating,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![
                wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                wire_in("files", "Files", TYPE_FILES, "Local attachment paths passed to the session.", false, false),
                param_in("harness", "Harness", TYPE_ELIV_HARNESS, WidgetKind::DynamicEnum, "Target interactive harness.", Some(json!("claude"))),
                param_in("profile", "Profile", TYPE_ELIV_PROFILE, WidgetKind::DynamicEnum, "Target profile override.", Some(json!(""))),
                param_in("project", "Project", TYPE_ELIV_PROJECT, WidgetKind::DynamicEnum, "Target project override.", Some(json!(""))),
                param_in("title", "Session title", TYPE_TEXT, WidgetKind::Text, "Initial session title.", Some(json!(""))),
                param_in("brief", "Prompt brief", TYPE_TEXT, WidgetKind::Multiline, "Synthesized task brief sent as the session's first prompt.", Some(json!(""))),
            ],
            outputs: vec![
                out("out", "Out", TYPE_FLOW, "Execution flow output."),
                out("session_id", "Session ID", TYPE_TEXT, "Created interactive session ID."),
            ],
        },
        NodeDescriptor {
            kind: "gate.approval".to_string(),
            category: "Outputs".to_string(),
            subcategory: Some("Safety".to_string()),
            label: "Approval Gate".to_string(),
            description: "Pauses the workflow run in ELIV's Waiting strip for 1-click Approve, Edit, or Reject.".to_string(),
            doc_bullets: vec![
                "Survives daemon restarts cleanly in SQLite.".to_string(),
                "Supports inline payload edits before approving downstream actions.".to_string(),
            ],
            side_effect_level: SideEffectLevel::Pure,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![
                wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                param_in("title", "Title", TYPE_TEXT, WidgetKind::Text, "Short title displayed in ELIV's Waiting strip.", Some(json!("Approve action?"))),
                param_in("message", "Preview message", TYPE_TEXT, WidgetKind::Multiline, "Human-readable preview of what will happen.", Some(json!(""))),
                param_in("payload", "Editable payload", TYPE_JSON, WidgetKind::JsonEditor, "Structured payload editable before approval.", Some(json!({}))),
            ],
            outputs: vec![
                out("approved", "Approved", TYPE_FLOW, "Activated when the user approves."),
                out("rejected", "Rejected", TYPE_FLOW, "Activated when the user rejects."),
                out("ok", "Approved?", TYPE_BOOL, "True if approved, false if rejected."),
                out("payload", "Final payload", TYPE_JSON, "Approved (or edited) JSON payload."),
            ],
        },
        NodeDescriptor {
            kind: "action.github_pr".to_string(),
            category: "Outputs".to_string(),
            subcategory: Some("GitHub".to_string()),
            label: "GitHub PR Action".to_string(),
            description: "Posts a review, comment, approval (LGTM), or label on a GitHub PR via `gh`.".to_string(),
            doc_bullets: vec![
                "Safe by default: `require_approval` is on and strictly non-wirable.".to_string(),
            ],
            side_effect_level: SideEffectLevel::Mutating,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![
                wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                param_in("operation", "Operation", TYPE_GITHUB_PR_OP, WidgetKind::EnumSelect, "PR write operation.", Some(json!("comment"))),
                param_in("repo", "Repository", TYPE_TEXT, WidgetKind::Text, "Target `owner/repo` (defaults to trigger repo).", Some(json!(""))),
                param_in("pr_number", "PR number", TYPE_NUMBER, WidgetKind::NumberStepper, "Target PR number (defaults to trigger PR).", None),
                param_in("body", "Body", TYPE_TEXT, WidgetKind::Multiline, "Review or comment body.", Some(json!(""))),
                param_in("comments", "Line comments", TYPE_JSON, WidgetKind::JsonEditor, "Optional structured review comments array.", Some(json!([]))),
                policy_in("require_approval", "Require approval", TYPE_BOOL, WidgetKind::BoolToggle, "Pause in Waiting strip before writing to GitHub.", Some(json!(true))),
            ],
            outputs: vec![
                out("out", "Out", TYPE_FLOW, "Activated on success."),
                out("error", "Error", TYPE_FLOW, "Activated if `gh` command fails."),
                out("ok", "OK?", TYPE_BOOL, "True when the PR action succeeded."),
                out("result", "Result", TYPE_JSON, "Action response metadata."),
            ],
        },
        NodeDescriptor {
            kind: "action.http".to_string(),
            category: "Outputs".to_string(),
            subcategory: Some("External".to_string()),
            label: "HTTP Request".to_string(),
            description: "Executes an HTTP request with `{{secret.NAME}}` header resolution and 2xx/error branching.".to_string(),
            doc_bullets: vec![
                "Non-GET requests default to `require_approval: true`.".to_string(),
            ],
            side_effect_level: SideEffectLevel::Mutating,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![
                wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                param_in("method", "Method", TYPE_HTTP_METHOD, WidgetKind::EnumSelect, "HTTP verb.", Some(json!("GET"))),
                param_in("url", "URL", TYPE_TEXT, WidgetKind::Text, "Target HTTP(S) URL.", Some(json!(""))),
                param_in("headers", "Headers", TYPE_JSON, WidgetKind::KeyValue, "Optional headers (may use `{{secret.NAME}}`).", Some(json!({}))),
                param_in("body", "Body", TYPE_JSON, WidgetKind::JsonEditor, "Optional JSON or text body.", None),
                policy_in("require_approval", "Require approval", TYPE_BOOL, WidgetKind::BoolToggle, "Pause in Waiting strip before executing mutating HTTP calls.", Some(json!(true))),
            ],
            outputs: vec![
                out("ok_flow", "2xx OK", TYPE_FLOW, "Activated on 2xx HTTP status."),
                out("error", "Error", TYPE_FLOW, "Activated on non-2xx or network error."),
                out("ok", "OK?", TYPE_BOOL, "True when status is 2xx."),
                out("status", "Status", TYPE_NUMBER, "HTTP status code."),
                out("body", "Response", TYPE_JSON, "Parsed JSON or text response body."),
            ],
        },
        NodeDescriptor {
            kind: "action.command".to_string(),
            category: "Outputs".to_string(),
            subcategory: Some("Local".to_string()),
            label: "Run Command".to_string(),
            description: "Runs a local command in the project workspace with deterministic pass (0) / fail (>0) branches.".to_string(),
            doc_bullets: vec![
                "Defaults to `require_approval: true` unless marked `read_only` or enabled autonomous.".to_string(),
            ],
            side_effect_level: SideEffectLevel::Mutating,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![
                wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                param_in("command", "Command", TYPE_TEXT, WidgetKind::Multiline, "Command to run in workspace.", Some(json!(""))),
                param_in("cwd", "Working dir", TYPE_TEXT, WidgetKind::Text, "Optional subfolder relative to project root.", Some(json!(""))),
                policy_in("read_only", "Read-only", TYPE_BOOL, WidgetKind::BoolToggle, "Marks command as read-only for dry-run / approval policy.", Some(json!(false))),
                policy_in("require_approval", "Require approval", TYPE_BOOL, WidgetKind::BoolToggle, "Pause in Waiting strip before running command.", Some(json!(true))),
            ],
            outputs: vec![
                out("pass", "Pass (0)", TYPE_FLOW, "Activated when exit code is 0."),
                out("fail", "Fail (>0)", TYPE_FLOW, "Activated when exit code is non-zero."),
                out("ok", "Passed?", TYPE_BOOL, "True when exit code is 0."),
                out("exit_code", "Exit code", TYPE_NUMBER, "Process exit code."),
                out("stdout", "Stdout", TYPE_TEXT, "Captured standard output (bounded)."),
            ],
        },
        NodeDescriptor {
            kind: "notify.eliv".to_string(),
            category: "Outputs".to_string(),
            subcategory: Some("ELIV".to_string()),
            label: "ELIV Notification".to_string(),
            description: "Posts a native ELIV desktop toast and Run Inbox summary.".to_string(),
            doc_bullets: vec![],
            side_effect_level: SideEffectLevel::ReadOnly,
            dynamic_outputs: DynamicPortsKind::None,
            inputs: vec![
                wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                param_in("title", "Title", TYPE_TEXT, WidgetKind::Text, "Notification title.", Some(json!("Workflow update"))),
                param_in("message", "Message", TYPE_TEXT, WidgetKind::Multiline, "Notification body.", Some(json!(""))),
                param_in("tone", "Tone", TYPE_NOTIFY_TONE, WidgetKind::EnumSelect, "Visual severity tone.", Some(json!("info"))),
            ],
            outputs: vec![out("out", "Out", TYPE_FLOW, "Execution flow output.")],
        },

        // --- Subgraphs ---
        NodeDescriptor {
            kind: "workflow.subgraph".to_string(),
            category: "Structure".to_string(),
            subcategory: Some("Subgraphs".to_string()),
            label: "Subgraph".to_string(),
            description: "Encapsulated inline subgraph with auto-exposed typed boundary ports.".to_string(),
            doc_bullets: vec![
                "Packs a selection of nodes into one reusable inline node without losing fidelity.".to_string(),
            ],
            side_effect_level: SideEffectLevel::Pure,
            dynamic_outputs: DynamicPortsKind::SubgraphBoundary,
            inputs: vec![],
            outputs: vec![],
        },
        NodeDescriptor {
            kind: "subgraph.input".to_string(),
            category: "Structure".to_string(),
            subcategory: Some("Subgraphs".to_string()),
            label: "Subgraph Input".to_string(),
            description: "Boundary input node inside an inline subgraph.".to_string(),
            doc_bullets: vec![],
            side_effect_level: SideEffectLevel::Pure,
            dynamic_outputs: DynamicPortsKind::SubgraphBoundary,
            inputs: vec![],
            outputs: vec![],
        },
        NodeDescriptor {
            kind: "subgraph.output".to_string(),
            category: "Structure".to_string(),
            subcategory: Some("Subgraphs".to_string()),
            label: "Subgraph Output".to_string(),
            description: "Boundary output node inside an inline subgraph.".to_string(),
            doc_bullets: vec![],
            side_effect_level: SideEffectLevel::Pure,
            dynamic_outputs: DynamicPortsKind::SubgraphBoundary,
            inputs: vec![],
            outputs: vec![],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_registers_builtins_and_marks_governance_controls_policy_static() {
        let types = TypeRegistry::with_builtins();
        let nodes = NodeRegistry::with_builtins();
        let snap = nodes.snapshot(&types);

        assert_eq!(snap.schema_version, 1);
        assert!(snap.nodes.len() >= 20);

        for kind in ["action.github_pr", "action.http", "action.command", "tool.custom"] {
            let desc = nodes.get(kind).expect(kind);
            let req = desc
                .inputs
                .iter()
                .find(|i| i.id == "require_approval")
                .expect("require_approval input");
            assert_eq!(
                req.mode,
                InputMode::PolicyStatic,
                "{kind}.require_approval must be PolicyStatic"
            );
        }

        let trigger = nodes.get("trigger.action").expect("trigger.action");
        let callable = trigger
            .inputs
            .iter()
            .find(|i| i.id == "agent_callable")
            .expect("agent_callable");
        assert_eq!(callable.mode, InputMode::PolicyStatic);
    }
}
