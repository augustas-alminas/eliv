//! Git pack: `git.read` (and future Phase 2C `git.worktree`).

use super::WorkflowPack;
use crate::catalog::{
    DynamicPortsKind, NodeRegistry, NodeRole, SideEffectLevel, WidgetKind, node_desc, out,
    policy_in,
};
use crate::types::{TYPE_NUMBER, TYPE_TOOL};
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
        nodes.register(node_desc(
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
        ));
    }
}
