//! ComfyUI-ready workflow engine crate:
//! - Open, namespaced [`TypeRegistry`] (primitives, static & dynamic enums, `ext.*` custom types)
//! - Schema-driven [`NodeRegistry`] (`NodeDescriptor`, `wire_only | widget_or_wire | policy_static`)
//! - Typed DAG IR ([`WorkflowGraph`]) with optional Containers, `Normal | Bypass | Mute`, and inline Subgraphs
//! - Graph validator (type compatibility, `policy_static` non-wirability, acyclicity, secret hygiene)
//! - Safe sandboxed expression evaluator & Mustache template renderer
//! - Async checkpoint runner with Dry-run, Simulation, Waiting approvals, and Retry from failed step

pub mod api_agent;
pub mod api_client;
pub mod api_providers;
pub mod catalog;
pub mod cron;
pub mod engine;
pub mod expr;
pub mod ir;
pub mod managed_agent;
pub mod packs;
pub mod templates;
pub mod tools;
pub mod types;
pub mod validate;
pub mod webhook;

pub use api_agent::{
    DirectApiAgentEnv, ExitPortSpec, SecretRenderer, parse_exit_ports, run_direct_api_agent,
    validate_json_schema,
};
pub use cron::{CronError, CronSchedule, ScheduleDecision};
pub use api_providers::{
    ApiBackendProvider, ApiExecutionMode, ApiProviderCapabilities, ApiProviderDescriptor,
    ApiProviderRegistry, HttpMethod, ManagedCostNotice, ManagedOutputResult, ManagedPollResult,
    ManagedSessionHandle, ManagedSessionState, ManagedStartRequest, PreparedHttpRequest,
    ProviderFieldSpec,
};
pub use managed_agent::{
    ManagedAgentEnv, ManagedProgressCallback, parse_managed_outcome, run_managed_agent,
};
pub use packs::{WorkflowPack, builtin_workflow_packs};
pub use templates::{BuiltinTemplateSpec, builtin_templates};
pub use api_client::{
    ApiChatRequest, ApiChatResponse, ApiClientConfig, ApiClientError, ApiHttpTransport, ApiUsage,
    AttachmentImage, ChatMessage, DirectApiClient, ToolCallRequest, ToolResultMessage, ToolSpec,
    build_http_client, estimate_cost_cents, load_image_attachments,
};

pub use catalog::{
    DynamicPortsKind, InputMode, InputSpec, NodeDescriptor, NodeRegistry, NodeRole, OutputSpec,
    SideEffectLevel, WidgetKind, WorkflowCatalogSnapshot,
};
pub use engine::{
    BackendLimiter, BoxFuture, DbCheckpointStore, EngineError, ExecutionLimits,
    MemoryCheckpointStore, ResumedApproval, RunCheckpointStore, RunOptions, RunResult,
    SimulatedOutcome, StepContext, StepOutcome, StepRunner, WorkflowEngine,
};
pub use expr::{ExprError, eval_bool, eval_expr, glob_match, lookup_path, render_template, render_value_templates};
pub use ir::{
    EdgeKind, GraphEdge, GraphNode, IrError, NodeGroup, NodeState, NodeUi, SubgraphBody,
    SubgraphPort, WORKFLOW_SCHEMA_VERSION, WorkflowGraph,
};
pub use types::{
    EnumOption, SocketShape, TYPE_BOOL, TYPE_ELIV_HARNESS, TYPE_ELIV_MODEL, TYPE_ELIV_PROFILE,
    TYPE_ELIV_PROJECT, TYPE_FILES, TYPE_FLOW, TYPE_GITHUB_PR_OP, TYPE_GITHUB_REVIEW_VERDICT,
    TYPE_HTTP_METHOD, TYPE_JSON, TYPE_NUMBER, TYPE_SKILL, TYPE_TEXT, TYPE_TOOL, TypeDescriptor,
    TypeError, TypeKind, TypeRegistry, validate_type_id,
};
pub use validate::{ValidationIssue, validate_graph};
pub use webhook::{
    ParsedGithubPrEvent, constant_time_eq, hex_encode, hmac_sha256, sha256,
    verify_hmac_sha256_header,
};
