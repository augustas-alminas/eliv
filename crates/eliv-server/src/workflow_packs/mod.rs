//! Per-area server step execution packs (`ServerStepPack` + `ServerStepPackRegistry`).
//!
//! Pairs 1:1 with `eliv_workflow::packs::WorkflowPack`: each integration pack owns its own
//! runtime step execution without editing a central `match` statement in `workflow_runner.rs`.

pub(crate) mod agents;
pub(crate) mod eliv_pack;
pub(crate) mod git;
pub(crate) mod github;
pub(crate) mod system;

use crate::workflow_runner::StepRuntime;
use eliv_workflow::{BoxFuture, StepContext, StepOutcome};
use std::sync::Arc;

/// Server-side step executor for one workflow integration pack.
pub(crate) trait ServerStepPack: Send + Sync {
    #[allow(dead_code)]
    fn pack_id(&self) -> &'static str;

    fn handles(&self, node_kind: &str) -> bool;

    fn execute<'a>(
        &'a self,
        runtime: &'a StepRuntime,
        ctx: &'a StepContext,
    ) -> BoxFuture<'a, StepOutcome>;
}

/// Ordered registry dispatching workflow step execution to the owning pack.
#[derive(Clone, Default)]
pub(crate) struct ServerStepPackRegistry {
    packs: Vec<Arc<dyn ServerStepPack>>,
}

impl ServerStepPackRegistry {
    pub(crate) fn with_builtins() -> Self {
        let mut reg = Self::default();
        reg.register(Arc::new(agents::AgentsStepPack));
        reg.register(Arc::new(eliv_pack::ElivStepPack));
        reg.register(Arc::new(git::GitStepPack));
        reg.register(Arc::new(github::GithubStepPack));
        reg.register(Arc::new(system::SystemStepPack));
        reg
    }

    pub(crate) fn register(&mut self, pack: Arc<dyn ServerStepPack>) {
        self.packs.push(pack);
    }

    pub(crate) async fn dispatch(&self, runtime: &StepRuntime, ctx: &StepContext) -> StepOutcome {
        for pack in &self.packs {
            if pack.handles(&ctx.node_kind) {
                return pack.execute(runtime, ctx).await;
            }
        }
        StepOutcome::Failed {
            error: format!("Unsupported workflow step kind '{}'", ctx.node_kind),
            trace: None,
        }
    }
}
