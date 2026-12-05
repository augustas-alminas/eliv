//! Schema-driven `NodeRegistry` (`NodeDescriptor`) exposed via `GET /api/workflows/catalog`.
//!
//! Every built-in node (and any future extension node `ext.<id>.*`) declares both its
//! orthogonal **`area`** (`core | agents | eliv | system | git | github | ext.<id>`) and its
//! functional **`role`** (`trigger | agent | logic | read | tool | action | value | structure`),
//! plus typed inputs (`wire_only | widget_or_wire | policy_static`), typed outputs, and
//! side-effect level so UIs render any node generically without per-node hardcoding.

use crate::types::{
    TYPE_AGENT_CONTEXT_MODE, TYPE_AGENT_RUNNER, TYPE_BOOL, TYPE_BUILTIN_TOOL, TYPE_ELIV_HARNESS,
    TYPE_ELIV_MODEL, TYPE_ELIV_PROFILE, TYPE_ELIV_PROJECT, TYPE_FILES, TYPE_FLOW,
    TYPE_GITHUB_PR_OP, TYPE_GITHUB_REVIEW_VERDICT, TYPE_HTTP_METHOD, TYPE_JSON, TYPE_NOTIFY_TONE,
    TYPE_NUMBER, TYPE_SKILL, TYPE_TEXT, TYPE_TOOL, TypeDescriptor, TypeRegistry,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Functional node type orthogonal to its integration `area`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeRole {
    Trigger,
    Agent,
    Logic,
    Read,
    Tool,
    Action,
    Value,
    Structure,
}

impl NodeRole {
    pub fn category_label(self) -> &'static str {
        match self {
            Self::Trigger => "Triggers",
            Self::Agent => "Agents",
            Self::Logic => "Logic",
            Self::Read => "Read",
            Self::Tool => "Tools",
            Self::Action => "Actions",
            Self::Value => "Values",
            Self::Structure => "Structure",
        }
    }
}

/// Controls whether a node parameter is a pure port, a hybrid widget/wire input,
/// or a non-wirable security/governance policy field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputMode {
    /// Pure graph socket (`in`/`entry`, `tools`, `skills`, `files`, `items`); always visible.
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
    /// Integration/domain pack (`core`, `agents`, `eliv`, `system`, `git`, `github`, or `ext.<id>`).
    pub area: String,
    /// Display label for `area` (`Core`, `Agents`, `ELIV`, `System`, `Git`, `GitHub`).
    pub area_label: String,
    /// Functional node type orthogonal to `area`.
    pub role: NodeRole,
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
    /// Legacy kinds kept executable for backward compatibility, hidden from the Node Browser.
    #[serde(default)]
    pub deprecated: bool,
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

fn area_display(area: &str) -> &'static str {
    match area {
        "core" => "Core",
        "agents" => "Agents",
        "eliv" => "ELIV",
        "system" => "System",
        "git" => "Git",
        "github" => "GitHub",
        _ => "Extension",
    }
}

#[allow(clippy::too_many_arguments)]
fn desc(
    kind: &str,
    area: &str,
    role: NodeRole,
    label: &str,
    description: &str,
    doc_bullets: &[&str],
    side_effect_level: SideEffectLevel,
    dynamic_outputs: DynamicPortsKind,
    inputs: Vec<InputSpec>,
    outputs: Vec<OutputSpec>,
) -> NodeDescriptor {
    let area_label = area_display(area).to_string();
    NodeDescriptor {
        kind: kind.to_string(),
        area: area.to_string(),
        area_label: area_label.clone(),
        role,
        category: role.category_label().to_string(),
        subcategory: Some(area_label),
        label: label.to_string(),
        description: description.to_string(),
        doc_bullets: doc_bullets.iter().map(|s| (*s).to_string()).collect(),
        side_effect_level,
        dynamic_outputs,
        deprecated: false,
        inputs,
        outputs,
    }
}

fn deprecated_desc(mut d: NodeDescriptor) -> NodeDescriptor {
    d.deprecated = true;
    d
}

fn builtin_descriptors() -> Vec<NodeDescriptor> {
    let mut list = Vec::new();
    list.extend(core_descriptors());
    list.extend(agents_descriptors());
    list.extend(eliv_descriptors());
    list.extend(system_descriptors());
    list.extend(git_descriptors());
    list.extend(github_descriptors());
    list.extend(legacy_descriptors());
    list
}

fn core_descriptors() -> Vec<NodeDescriptor> {
    vec![
        // Triggers
        desc(
            "trigger.action",
            "core",
            NodeRole::Trigger,
            "Action Input",
            "On-demand invocation with optional prompt notes, screenshots/files, and fields.",
            &[
                "Invoked from Run Action, pinned Project Actions, or Command Palette.",
                "Supports multimodal attachments (images/files) stored per run.",
            ],
            SideEffectLevel::Pure,
            DynamicPortsKind::None,
            vec![
                param_in("prompt_label", "Prompt label", TYPE_TEXT, WidgetKind::Text, "Placeholder label in Action launcher.", Some(json!("Describe the task..."))),
                policy_in("agent_callable", "Agent callable", TYPE_BOOL, WidgetKind::BoolToggle, "Allow agents to invoke this action via `eliv workflow run`.", Some(json!(false))),
            ],
            vec![
                out("out", "Out", TYPE_FLOW, "Execution flow output."),
                out("notes", "Notes", TYPE_TEXT, "User-entered prompt or notes."),
                out("files", "Files", TYPE_FILES, "Attached screenshot or file paths."),
                out("payload", "Payload", TYPE_JSON, "Full trigger JSON payload."),
            ],
        ),
        desc(
            "trigger.schedule",
            "core",
            NodeRole::Trigger,
            "Schedule",
            "Fires on a cron schedule with desktop sleep/wake safety.",
            &["Skips missed fires after sleep unless catch-up is explicitly enabled."],
            SideEffectLevel::Pure,
            DynamicPortsKind::None,
            vec![
                param_in("cron", "Cron expression", TYPE_TEXT, WidgetKind::Text, "Cron schedule (e.g. `30 6 * * MON-FRI`).", Some(json!("30 6 * * MON-FRI"))),
                policy_in("catch_up_latest", "Catch up latest", TYPE_BOOL, WidgetKind::BoolToggle, "Fire at most one catch-up run after sleep.", Some(json!(false))),
            ],
            vec![
                out("out", "Out", TYPE_FLOW, "Execution flow output."),
                out("payload", "Tick info", TYPE_JSON, "Scheduled timestamp and run metadata."),
            ],
        ),
        desc(
            "trigger.webhook",
            "core",
            NodeRole::Trigger,
            "Webhook",
            "Local HMAC-SHA256 verified webhook endpoint (`POST /api/webhooks/<binding_id>`).",
            &[
                "Refuses unverified deliveries when no secret is configured.",
                "Deduplicates retries using the configured delivery header.",
            ],
            SideEffectLevel::Pure,
            DynamicPortsKind::None,
            vec![
                policy_in("secret_ref", "HMAC secret", TYPE_TEXT, WidgetKind::Text, "Keyring secret ref (`{{secret.NAME}}`) used for HMAC-SHA256 verification.", Some(json!("{{secret.WEBHOOK_SECRET}}"))),
                param_in("signature_header", "Signature header", TYPE_TEXT, WidgetKind::Text, "HTTP header carrying `sha256=<hex>` signature.", Some(json!("X-Hub-Signature-256"))),
                param_in("dedup_header", "Delivery header", TYPE_TEXT, WidgetKind::Text, "HTTP header carrying unique delivery ID for idempotency.", Some(json!("X-GitHub-Delivery"))),
            ],
            vec![
                out("out", "Out", TYPE_FLOW, "Execution flow output."),
                out("headers", "Headers", TYPE_JSON, "Normalized incoming request headers."),
                out("payload", "Payload", TYPE_JSON, "Parsed webhook JSON body."),
            ],
        ),
        // Logic
        desc(
            "logic.router",
            "core",
            NodeRole::Logic,
            "Expression Router",
            "Routes execution to named output ports using sandboxed boolean expressions.",
            &[
                "Evaluates `branches` in order and activates the first matching port (or `default_port`).",
                "Supports `glob()`, `.any()`, `.all()`, `in`, `len()`, and boolean comparisons.",
            ],
            SideEffectLevel::Pure,
            DynamicPortsKind::RouterBranches,
            vec![
                wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                wire_in("data", "Data", TYPE_JSON, "Optional extra JSON context exposed as `input`.", false, false),
                param_in("branches", "Branch rules", TYPE_JSON, WidgetKind::RuleList, "Ordered `{ port, expr }` rules.", Some(json!([]))),
                param_in("default_port", "Default port", TYPE_TEXT, WidgetKind::Text, "Fallback port when no branch rule matches.", Some(json!("default"))),
            ],
            vec![out("matched_port", "Matched port", TYPE_TEXT, "Name of the chosen output port.")],
        ),
        desc(
            "logic.if_bool",
            "core",
            NodeRole::Logic,
            "If Boolean",
            "Deterministic true/false branch driven by a boolean wire or toggle.",
            &[],
            SideEffectLevel::Pure,
            DynamicPortsKind::None,
            vec![
                wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                param_in("cond", "Condition", TYPE_BOOL, WidgetKind::BoolToggle, "Boolean condition to branch on.", Some(json!(true))),
            ],
            vec![
                out("true", "True", TYPE_FLOW, "Activated when condition is true."),
                out("false", "False", TYPE_FLOW, "Activated when condition is false."),
            ],
        ),
        desc(
            "logic.transform",
            "core",
            NodeRole::Logic,
            "Transform",
            "Deterministic Mustache template and JSON mapping with zero token cost.",
            &[],
            SideEffectLevel::Pure,
            DynamicPortsKind::None,
            vec![
                wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, false),
                wire_in("data", "Input", TYPE_JSON, "Upstream JSON value available as `input`.", false, false),
                param_in("template", "Template", TYPE_TEXT, WidgetKind::Multiline, "Mustache template string (`{{node.field}}`).", Some(json!(""))),
                param_in("json_template", "JSON mapping", TYPE_JSON, WidgetKind::JsonEditor, "Optional structured JSON output template.", None),
            ],
            vec![
                out("out", "Out", TYPE_FLOW, "Execution flow output."),
                out("text", "Text", TYPE_TEXT, "Rendered text output."),
                out("json", "JSON", TYPE_JSON, "Rendered JSON output."),
            ],
        ),
        desc(
            "logic.dedup",
            "core",
            NodeRole::Logic,
            "Deduplicate Items",
            "Filters an array to unseen items using durable SQLite cursors; baseline-seeds on first run.",
            &[
                "With `seed_first_run` on, the first run records current items as baseline without firing downstream actions.",
                "Supports comma-separated composite key paths such as `number,head_sha`.",
            ],
            SideEffectLevel::Pure,
            DynamicPortsKind::None,
            vec![
                wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                wire_in("items", "Items", TYPE_JSON, "Array of JSON items to deduplicate.", false, true),
                param_in("key_path", "Key path", TYPE_TEXT, WidgetKind::Text, "Dot-path or comma-separated fields forming the dedup key.", Some(json!("dedup_key"))),
                param_in("namespace", "Cursor namespace", TYPE_TEXT, WidgetKind::Text, "Optional cursor namespace (defaults to node id).", Some(json!(""))),
                policy_in("seed_first_run", "Seed baseline first run", TYPE_BOOL, WidgetKind::BoolToggle, "Record existing items on first run without triggering downstream steps.", Some(json!(true))),
                policy_in("max_per_run", "Max items per run", TYPE_NUMBER, WidgetKind::NumberStepper, "Maximum unseen items emitted per run (0 = unlimited).", Some(json!(5))),
            ],
            vec![
                out("new_items", "New items", TYPE_FLOW, "Activated when at least one unseen item remains."),
                out("empty", "None new", TYPE_FLOW, "Activated when no unseen items remain (or baseline seeded)."),
                out("items", "Unseen items", TYPE_JSON, "Filtered array of unseen items."),
                out("count", "Count", TYPE_NUMBER, "Number of unseen items emitted."),
                out("seeded", "Baseline seeded?", TYPE_BOOL, "True if this run seeded the initial cursor baseline."),
            ],
        ),
        desc(
            "logic.for_each",
            "core",
            NodeRole::Logic,
            "For Each Item",
            "Iterates over an array sequentially through an optional inline subgraph or emits bounded items.",
            &[
                "Exposes `item` and `index` into an embedded subgraph without creating graph cycles.",
                "Caps iteration count via `max_items` (`0` = unlimited).",
            ],
            SideEffectLevel::Pure,
            DynamicPortsKind::SubgraphBoundary,
            vec![
                wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                wire_in("items", "Items", TYPE_JSON, "Array of JSON items to iterate.", false, true),
                policy_in("max_items", "Max items", TYPE_NUMBER, WidgetKind::NumberStepper, "Maximum items processed per run (0 = unlimited).", Some(json!(10))),
                param_in("continue_on_error", "Continue on error", TYPE_BOOL, WidgetKind::BoolToggle, "Continue processing remaining items if one iteration fails.", Some(json!(true))),
            ],
            vec![
                out("done", "Done", TYPE_FLOW, "Activated after iterating one or more items."),
                out("empty", "Empty", TYPE_FLOW, "Activated when the input array is empty."),
                out("results", "Results", TYPE_JSON, "Array of per-item outputs."),
                out("count", "Count", TYPE_NUMBER, "Total items processed."),
                out("failed_count", "Failed", TYPE_NUMBER, "Number of failed item iterations."),
            ],
        ),
        // Gate / Action
        desc(
            "gate.approval",
            "core",
            NodeRole::Action,
            "Approval Gate",
            "Pauses the run in ELIV's Waiting strip for 1-click Approve, Edit, or Reject.",
            &[
                "Survives daemon restarts cleanly in SQLite.",
                "Supports inline payload edits before approving downstream actions.",
            ],
            SideEffectLevel::Pure,
            DynamicPortsKind::None,
            vec![
                wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                param_in("title", "Title", TYPE_TEXT, WidgetKind::Text, "Short title displayed in ELIV's Waiting strip.", Some(json!("Approve action?"))),
                param_in("message", "Preview message", TYPE_TEXT, WidgetKind::Multiline, "Human-readable preview of what will happen.", Some(json!(""))),
                param_in("payload", "Editable payload", TYPE_JSON, WidgetKind::JsonEditor, "Structured payload editable before approval.", Some(json!({}))),
            ],
            vec![
                out("approved", "Approved", TYPE_FLOW, "Activated when the user approves."),
                out("rejected", "Rejected", TYPE_FLOW, "Activated when the user rejects."),
                out("ok", "Approved?", TYPE_BOOL, "True if approved, false if rejected."),
                out("payload", "Final payload", TYPE_JSON, "Approved (or edited) JSON payload."),
            ],
        ),
        // Values (primitives)
        desc(
            "primitive.text",
            "core",
            NodeRole::Value,
            "Text",
            "Typed text literal wirable into any compatible text or enum input.",
            &[],
            SideEffectLevel::Pure,
            DynamicPortsKind::None,
            vec![param_in("value", "Value", TYPE_TEXT, WidgetKind::Multiline, "Text value.", Some(json!("")))],
            vec![out("value", "Text", TYPE_TEXT, "Text value output.")],
        ),
        desc(
            "primitive.number",
            "core",
            NodeRole::Value,
            "Number",
            "Typed numeric literal.",
            &[],
            SideEffectLevel::Pure,
            DynamicPortsKind::None,
            vec![param_in("value", "Value", TYPE_NUMBER, WidgetKind::NumberStepper, "Numeric value.", Some(json!(0)))],
            vec![out("value", "Number", TYPE_NUMBER, "Numeric output.")],
        ),
        desc(
            "primitive.bool",
            "core",
            NodeRole::Value,
            "Boolean",
            "Typed boolean toggle literal.",
            &[],
            SideEffectLevel::Pure,
            DynamicPortsKind::None,
            vec![param_in("value", "Value", TYPE_BOOL, WidgetKind::BoolToggle, "Boolean value.", Some(json!(false)))],
            vec![out("value", "Bool", TYPE_BOOL, "Boolean output.")],
        ),
        desc(
            "primitive.files",
            "core",
            NodeRole::Value,
            "Files",
            "List of workspace or attachment file paths.",
            &[],
            SideEffectLevel::Pure,
            DynamicPortsKind::None,
            vec![param_in("value", "Files", TYPE_FILES, WidgetKind::FilesList, "File path list.", Some(json!([])))],
            vec![out("value", "Files", TYPE_FILES, "File paths output.")],
        ),
        desc(
            "primitive.json",
            "core",
            NodeRole::Value,
            "JSON",
            "Typed JSON object or array literal.",
            &[],
            SideEffectLevel::Pure,
            DynamicPortsKind::None,
            vec![param_in("value", "JSON", TYPE_JSON, WidgetKind::JsonEditor, "Structured JSON literal.", Some(json!({})))],
            vec![out("value", "JSON", TYPE_JSON, "JSON value output.")],
        ),
        // Structure
        desc(
            "workflow.subgraph",
            "core",
            NodeRole::Structure,
            "Subgraph",
            "Encapsulated inline subgraph with auto-exposed typed boundary ports.",
            &["Packs a selection of nodes into one reusable inline node without losing fidelity."],
            SideEffectLevel::Pure,
            DynamicPortsKind::SubgraphBoundary,
            vec![],
            vec![],
        ),
        desc(
            "subgraph.input",
            "core",
            NodeRole::Structure,
            "Subgraph Input",
            "Boundary input node inside an inline subgraph.",
            &[],
            SideEffectLevel::Pure,
            DynamicPortsKind::SubgraphBoundary,
            vec![],
            vec![],
        ),
        desc(
            "subgraph.output",
            "core",
            NodeRole::Structure,
            "Subgraph Output",
            "Boundary output node inside an inline subgraph.",
            &[],
            SideEffectLevel::Pure,
            DynamicPortsKind::SubgraphBoundary,
            vec![],
            vec![],
        ),
    ]
}

fn agents_descriptors() -> Vec<NodeDescriptor> {
    vec![
        desc(
            "agent",
            "agents",
            NodeRole::Agent,
            "Agent",
            "AI agent step (Direct API tool loop or watchable Local PTY worker) with named Exit Ports.",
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
            vec![
                out("result", "Result", TYPE_JSON, "Structured JSON payload emitted on the chosen Exit Port."),
                out("text", "Summary", TYPE_TEXT, "Plain-text summary of the agent result."),
            ],
        ),
        desc(
            "skill.card",
            "agents",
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
        desc(
            "tool.custom",
            "agents",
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
    ]
}

fn eliv_descriptors() -> Vec<NodeDescriptor> {
    vec![
        desc(
            "eliv.workspace.files",
            "eliv",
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
        desc(
            "session.handoff",
            "eliv",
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
        desc(
            "notify.eliv",
            "eliv",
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
    ]
}

fn system_descriptors() -> Vec<NodeDescriptor> {
    vec![
        desc(
            "trigger.poll_command",
            "system",
            NodeRole::Trigger,
            "Command Poller",
            "Polls a command returning JSON items and triggers once per unseen dedup key.",
            &["Supports GitLab (`glab`), Linear, CI trackers, or custom local scripts."],
            SideEffectLevel::ReadOnly,
            DynamicPortsKind::None,
            vec![
                param_in("command", "Command", TYPE_TEXT, WidgetKind::Multiline, "Command printing a JSON array or object.", Some(json!(""))),
                param_in("dedup_key", "Dedup key path", TYPE_TEXT, WidgetKind::Text, "Dot-path inside each JSON item used for deduplication.", Some(json!("id"))),
                param_in("poll_interval_secs", "Poll interval (s)", TYPE_NUMBER, WidgetKind::NumberStepper, "Polling interval in seconds.", Some(json!(300))),
                policy_in("wake_burst_cap", "Wake burst cap", TYPE_NUMBER, WidgetKind::NumberStepper, "Max queued items per poll (0 = unlimited).", Some(json!(3))),
            ],
            vec![
                out("out", "Out", TYPE_FLOW, "Execution flow output."),
                out("payload", "Item", TYPE_JSON, "Unseen item JSON payload."),
            ],
        ),
        desc(
            "action.command",
            "system",
            NodeRole::Action,
            "Run Command",
            "Runs a local command in the project workspace with deterministic pass (0) / fail (>0) branches.",
            &["Defaults to `require_approval: true` unless marked `read_only` or enabled autonomous."],
            SideEffectLevel::Mutating,
            DynamicPortsKind::None,
            vec![
                wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                param_in("command", "Command", TYPE_TEXT, WidgetKind::Multiline, "Command to run in workspace.", Some(json!(""))),
                param_in("cwd", "Working dir", TYPE_TEXT, WidgetKind::Text, "Optional subfolder relative to project root.", Some(json!(""))),
                policy_in("read_only", "Read-only", TYPE_BOOL, WidgetKind::BoolToggle, "Marks command as read-only for dry-run / approval policy.", Some(json!(false))),
                policy_in("require_approval", "Require approval", TYPE_BOOL, WidgetKind::BoolToggle, "Pause in Waiting strip before running command.", Some(json!(true))),
            ],
            vec![
                out("pass", "Pass (0)", TYPE_FLOW, "Activated when exit code is 0."),
                out("fail", "Fail (>0)", TYPE_FLOW, "Activated when exit code is non-zero."),
                out("ok", "Passed?", TYPE_BOOL, "True when exit code is 0."),
                out("exit_code", "Exit code", TYPE_NUMBER, "Process exit code."),
                out("stdout", "Stdout", TYPE_TEXT, "Captured standard output (bounded)."),
            ],
        ),
        desc(
            "action.http",
            "system",
            NodeRole::Action,
            "HTTP Request",
            "Executes an HTTP request with `{{secret.NAME}}` header resolution and 2xx/error branching.",
            &["Non-GET requests default to `require_approval: true`."],
            SideEffectLevel::Mutating,
            DynamicPortsKind::None,
            vec![
                wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                param_in("method", "Method", TYPE_HTTP_METHOD, WidgetKind::EnumSelect, "HTTP verb.", Some(json!("GET"))),
                param_in("url", "URL", TYPE_TEXT, WidgetKind::Text, "Target HTTP(S) URL.", Some(json!(""))),
                param_in("headers", "Headers", TYPE_JSON, WidgetKind::KeyValue, "Optional headers (may use `{{secret.NAME}}`).", Some(json!({}))),
                param_in("body", "Body", TYPE_JSON, WidgetKind::JsonEditor, "Optional JSON or text body.", None),
                policy_in("require_approval", "Require approval", TYPE_BOOL, WidgetKind::BoolToggle, "Pause in Waiting strip before executing mutating HTTP calls.", Some(json!(true))),
            ],
            vec![
                out("ok_flow", "2xx OK", TYPE_FLOW, "Activated on 2xx HTTP status."),
                out("error", "Error", TYPE_FLOW, "Activated on non-2xx or network error."),
                out("ok", "OK?", TYPE_BOOL, "True when status is 2xx."),
                out("status", "Status", TYPE_NUMBER, "HTTP status code."),
                out("body", "Response", TYPE_JSON, "Parsed JSON or text response body."),
            ],
        ),
    ]
}

fn git_descriptors() -> Vec<NodeDescriptor> {
    vec![desc(
        "git.read",
        "git",
        NodeRole::Tool,
        "Git Read",
        "Lock-free read-only git status, diff, and log tool (`--no-optional-locks`) wired into an Agent.",
        &["Never holds `.git/index.lock`; safe on large repositories."],
        SideEffectLevel::ReadOnly,
        DynamicPortsKind::None,
        vec![
            policy_in("max_file_bytes", "Max output bytes", TYPE_NUMBER, WidgetKind::NumberStepper, "Maximum bytes returned per git read.", Some(json!(65536))),
        ],
        vec![out("tool", "Tool", TYPE_TOOL, "Capability wire for an Agent's `tools` port.")],
    )]
}

fn github_descriptors() -> Vec<NodeDescriptor> {
    vec![
        desc(
            "github.trigger.pr_event",
            "github",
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
        desc(
            "github.pr.list",
            "github",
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
        desc(
            "github.pr.read",
            "github",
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
        desc(
            "github.pr.review",
            "github",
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
        desc(
            "github.pr.comment",
            "github",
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
        desc(
            "github.pr.label",
            "github",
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
    ]
}

fn legacy_descriptors() -> Vec<NodeDescriptor> {
    vec![
        deprecated_desc(desc(
            "trigger.github_pr",
            "github",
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
        deprecated_desc(desc(
            "tool.builtin",
            "core",
            NodeRole::Tool,
            "Built-in Tool (Legacy)",
            "Legacy tool selector; prefer area-owned `eliv.workspace.files`, `git.read`, or `github.pr.read`.",
            &[],
            SideEffectLevel::ReadOnly,
            DynamicPortsKind::None,
            vec![
                param_in("tool", "Tool", TYPE_BUILTIN_TOOL, WidgetKind::EnumSelect, "Built-in read-only workspace tool.", Some(json!("fs.workspace"))),
                policy_in("max_file_bytes", "Max file bytes", TYPE_NUMBER, WidgetKind::NumberStepper, "Maximum bytes returned per file read.", Some(json!(65536))),
            ],
            vec![out("tool", "Tool", TYPE_TOOL, "Capability wire for an Agent's `tools` port.")],
        )),
        deprecated_desc(desc(
            "action.github_pr",
            "github",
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
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_exposes_orthogonal_area_and_role_and_marks_policy_static() {
        let types = TypeRegistry::with_builtins();
        let nodes = NodeRegistry::with_builtins();
        let snap = nodes.snapshot(&types);

        assert_eq!(snap.schema_version, 1);
        assert!(snap.nodes.len() >= 28);

        // Verify area-owned nodes carry both area and role cleanly.
        let pr_review = nodes.get("github.pr.review").expect("github.pr.review");
        assert_eq!(pr_review.area, "github");
        assert_eq!(pr_review.role, NodeRole::Action);
        assert!(!pr_review.deprecated);

        let pr_list = nodes.get("github.pr.list").expect("github.pr.list");
        assert_eq!(pr_list.area, "github");
        assert_eq!(pr_list.role, NodeRole::Read);

        let ws_files = nodes.get("eliv.workspace.files").expect("eliv.workspace.files");
        assert_eq!(ws_files.area, "eliv");
        assert_eq!(ws_files.role, NodeRole::Tool);

        let git_read = nodes.get("git.read").expect("git.read");
        assert_eq!(git_read.area, "git");
        assert_eq!(git_read.role, NodeRole::Tool);

        for kind in [
            "github.pr.review",
            "github.pr.comment",
            "github.pr.label",
            "action.github_pr",
            "action.http",
            "action.command",
            "tool.custom",
        ] {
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

        let dedup = nodes.get("logic.dedup").expect("logic.dedup");
        let seed = dedup
            .inputs
            .iter()
            .find(|i| i.id == "seed_first_run")
            .expect("seed_first_run");
        assert_eq!(seed.mode, InputMode::PolicyStatic);

        let trigger = nodes.get("trigger.action").expect("trigger.action");
        let callable = trigger
            .inputs
            .iter()
            .find(|i| i.id == "agent_callable")
            .expect("agent_callable");
        assert_eq!(callable.mode, InputMode::PolicyStatic);
    }
}
