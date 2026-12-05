//! Composable per-area workflow node packs (`WorkflowPack`).
//!
//! Each integration/domain pack (`core`, `agents`, `eliv`, `system`, `git`, `github`, or any
//! future `ext.<id>`) registers its own node descriptors (and optional extension types) in one
//! self-contained module rather than editing a central switch.

pub mod agents;
pub mod core;
pub mod eliv;
pub mod git;
pub mod github;
pub mod system;

use crate::catalog::NodeRegistry;
use crate::types::TypeRegistry;
use std::sync::Arc;

/// A self-contained workflow node/type pack for one domain area.
pub trait WorkflowPack: Send + Sync {
    /// Area identifier (`core`, `agents`, `eliv`, `system`, `git`, `github`, or `ext.<id>`).
    fn id(&self) -> &'static str;

    /// Human-readable area title shown in the Node Browser (`Core`, `Agents`, `ELIV`, ...).
    fn label(&self) -> &'static str;

    /// Optionally registers pack-specific custom or enum types.
    fn register_types(&self, _types: &mut TypeRegistry) {}

    /// Registers all node descriptors owned by this pack.
    fn register_nodes(&self, nodes: &mut NodeRegistry);
}

/// Returns the ordered set of built-in workflow packs.
pub fn builtin_workflow_packs() -> Vec<Arc<dyn WorkflowPack>> {
    vec![
        Arc::new(core::CorePack),
        Arc::new(agents::AgentsPack),
        Arc::new(eliv::ElivPack),
        Arc::new(system::SystemPack),
        Arc::new(git::GitPack),
        Arc::new(github::GithubPack),
    ]
}
