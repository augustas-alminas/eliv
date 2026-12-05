//! Schema-driven `NodeRegistry` (`NodeDescriptor`) exposed via `GET /api/workflows/catalog`.
//!
//! Every built-in node (and any future extension node `ext.<id>.*`) is contributed by a
//! per-area [`WorkflowPack`](crate::packs::WorkflowPack) and declares both its orthogonal
//! **`area`** (`core | agents | eliv | system | git | github | ext.<id>`) and its functional
//! **`role`** (`trigger | agent | logic | read | tool | action | value | structure`), plus
//! typed inputs (`wire_only | widget_or_wire | policy_static`), typed outputs, and side-effect
//! level so UIs render any node generically without per-node hardcoding.

use crate::api_providers::{ApiProviderDescriptor, ApiProviderRegistry};
use crate::packs::{WorkflowPack, builtin_workflow_packs};
use crate::types::{TypeDescriptor, TypeRegistry};
use serde::{Deserialize, Serialize};
use serde_json::Value;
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
    #[serde(default)]
    pub api_providers: Vec<ApiProviderDescriptor>,
}

#[derive(Debug, Clone, Default)]
pub struct NodeRegistry {
    nodes: BTreeMap<String, NodeDescriptor>,
}

impl NodeRegistry {
    pub fn with_builtins() -> Self {
        let mut reg = Self::default();
        for pack in builtin_workflow_packs() {
            reg.register_pack(&*pack);
        }
        reg
    }

    pub fn register_pack(&mut self, pack: &dyn WorkflowPack) {
        pack.register_nodes(self);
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
        self.snapshot_with_providers(types, &ApiProviderRegistry::with_builtins())
    }

    pub fn snapshot_with_providers(
        &self,
        types: &TypeRegistry,
        providers: &ApiProviderRegistry,
    ) -> WorkflowCatalogSnapshot {
        WorkflowCatalogSnapshot {
            schema_version: 1,
            types: types.list(),
            nodes: self.list(),
            api_providers: providers.descriptors(),
        }
    }
}

pub(crate) fn wire_in(
    id: &str,
    label: &str,
    type_id: &str,
    doc: &str,
    multi: bool,
    required: bool,
) -> InputSpec {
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

pub(crate) fn param_in(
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

pub(crate) fn policy_in(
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

pub(crate) fn out(id: &str, label: &str, type_id: &str, doc: &str) -> OutputSpec {
    OutputSpec {
        id: id.to_string(),
        label: label.to_string(),
        type_id: type_id.to_string(),
        doc: doc.to_string(),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn node_desc(
    kind: &str,
    area: &str,
    area_label: &str,
    role: NodeRole,
    label: &str,
    description: &str,
    doc_bullets: &[&str],
    side_effect_level: SideEffectLevel,
    dynamic_outputs: DynamicPortsKind,
    inputs: Vec<InputSpec>,
    outputs: Vec<OutputSpec>,
) -> NodeDescriptor {
    NodeDescriptor {
        kind: kind.to_string(),
        area: area.to_string(),
        area_label: area_label.to_string(),
        role,
        category: role.category_label().to_string(),
        subcategory: Some(area_label.to_string()),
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

pub(crate) fn deprecated_desc(mut d: NodeDescriptor) -> NodeDescriptor {
    d.deprecated = true;
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_exposes_orthogonal_area_and_role_api_providers_and_marks_policy_static() {
        let types = TypeRegistry::with_builtins();
        let nodes = NodeRegistry::with_builtins();
        let snap = nodes.snapshot(&types);

        assert_eq!(snap.schema_version, 1);
        assert!(snap.nodes.len() >= 28);
        assert_eq!(snap.api_providers.len(), 5);

        let pr_review = nodes.get("github.pr.review").expect("github.pr.review");
        assert_eq!(pr_review.area, "github");
        assert_eq!(pr_review.role, NodeRole::Action);
        assert!(!pr_review.deprecated);

        let pr_list = nodes.get("github.pr.list").expect("github.pr.list");
        assert_eq!(pr_list.area, "github");
        assert_eq!(pr_list.role, NodeRole::Read);

        let ws_files = nodes
            .get("eliv.workspace.files")
            .expect("eliv.workspace.files");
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
