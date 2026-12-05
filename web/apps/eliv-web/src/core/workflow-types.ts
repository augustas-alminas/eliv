/** Domain types mirroring `eliv-core::workflows` and `eliv-workflow`. */

export type InputMode = 'wire_only' | 'widget_or_wire' | 'policy_static';
export type WidgetKind =
  | 'text'
  | 'multiline'
  | 'number_stepper'
  | 'bool_toggle'
  | 'enum_select'
  | 'dynamic_enum'
  | 'files_list'
  | 'json_editor'
  | 'rule_list'
  | 'key_value'
  | 'output_ports';
export type SideEffectLevel = 'pure' | 'read_only' | 'mutating';
export type NodeRole = 'trigger' | 'agent' | 'logic' | 'read' | 'tool' | 'action' | 'value' | 'structure';
export type DynamicPortsKind = 'none' | 'router_branches' | 'agent_exit_ports' | 'subgraph_boundary';
export type NodeState = 'normal' | 'bypass' | 'mute';
export type EdgeKind = 'flow' | 'data' | 'tool' | 'skill';

export interface EnumOption {
  readonly value: string;
  readonly label: string;
  readonly description?: string | null;
}

export interface TypeDescriptor {
  readonly id: string;
  readonly label: string;
  readonly kind: 'primitive' | 'static_enum' | 'dynamic_enum' | 'custom' | 'opaque';
  readonly socket_shape?: 'circle' | 'diamond' | 'square';
  readonly shape_hint?: 'circle' | 'diamond' | 'square' | 'pill';
  readonly color_hint?: string;
  readonly options?: readonly EnumOption[];
}

export interface InputSpec {
  readonly id: string;
  readonly label: string;
  readonly type_id: string;
  readonly mode: InputMode;
  readonly widget?: WidgetKind | null;
  readonly doc: string;
  readonly default?: unknown;
  readonly multi: boolean;
  readonly required: boolean;
}

export interface OutputSpec {
  readonly id: string;
  readonly label: string;
  readonly type_id: string;
  readonly doc: string;
}

export interface NodeDescriptor {
  readonly kind: string;
  readonly area?: string;
  readonly area_label?: string;
  readonly role?: NodeRole;
  readonly category: string;
  readonly subcategory?: string | null;
  readonly label: string;
  readonly description: string;
  readonly doc_bullets: readonly string[];
  readonly side_effect_level: SideEffectLevel;
  readonly dynamic_outputs: DynamicPortsKind;
  readonly deprecated?: boolean;
  readonly inputs: readonly InputSpec[];
  readonly outputs: readonly OutputSpec[];
}

export type ApiExecutionMode = 'direct_chat' | 'managed_async';

export interface ApiProviderCapabilities {
  readonly vision: boolean;
  readonly tool_calling: boolean;
  readonly prompt_caching: boolean;
  readonly managed_async: boolean;
  readonly model_discovery: boolean;
}

export interface ManagedCostNotice {
  readonly active_session_hour_usd: number;
  readonly summary: string;
}

export interface ProviderFieldSpec {
  readonly id: string;
  readonly label: string;
  readonly widget: WidgetKind;
  readonly doc: string;
  readonly placeholder?: string | null;
  readonly default?: unknown;
  readonly options?: readonly EnumOption[];
}

export interface ApiProviderDescriptor {
  readonly kind: ApiBackendKind;
  readonly id: string;
  readonly label: string;
  readonly short_label: string;
  readonly description: string;
  readonly execution_mode: ApiExecutionMode;
  readonly default_base_url?: string | null;
  readonly requires_base_url: boolean;
  readonly requires_api_key: boolean;
  readonly base_url_placeholder: string;
  readonly model_placeholder: string;
  readonly capabilities: ApiProviderCapabilities;
  readonly cost_notice?: ManagedCostNotice | null;
  readonly extra_fields?: readonly ProviderFieldSpec[];
}

export interface WorkflowCatalogSnapshot {
  readonly schema_version: number;
  readonly types: readonly TypeDescriptor[];
  readonly nodes: readonly NodeDescriptor[];
  readonly api_providers?: readonly ApiProviderDescriptor[];
}

export interface NodeUi {
  readonly x: number;
  readonly y: number;
  readonly width?: number | null;
  readonly height?: number | null;
}

export interface NodeGroup {
  readonly id: string;
  readonly title: string;
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
  readonly tone?: string | null;
  readonly color?: string | null;
  readonly state: NodeState;
  readonly pinned: boolean;
  readonly bypassed?: boolean;
}

export interface SubgraphPort {
  readonly id: string;
  readonly label: string;
  readonly type_id: string;
}

export interface SubgraphBody {
  readonly inputs: readonly SubgraphPort[];
  readonly outputs: readonly SubgraphPort[];
  readonly groups: readonly NodeGroup[];
  readonly nodes: readonly GraphNode[];
  readonly edges: readonly GraphEdge[];
}

export interface GraphNode {
  readonly id: string;
  readonly kind: string;
  readonly label: string;
  readonly config: Readonly<Record<string, unknown>>;
  readonly state: NodeState;
  readonly pinned: boolean;
  readonly collapsed: boolean;
  readonly color?: string | null;
  readonly subgraph?: SubgraphBody | null;
  readonly ui: NodeUi;
}

export interface GraphEdge {
  readonly id: string;
  readonly kind: EdgeKind;
  readonly from: string;
  readonly from_port: string;
  readonly to: string;
  readonly to_port: string;
}

export interface WorkflowGraph {
  readonly schema_version: number;
  readonly id: string;
  readonly name: string;
  readonly description: string;
  readonly groups: readonly NodeGroup[];
  readonly nodes: readonly GraphNode[];
  readonly edges: readonly GraphEdge[];
}

export interface ValidationIssue {
  readonly code: string;
  readonly message: string;
  readonly node_id?: string | null;
  readonly edge_id?: string | null;
}

export interface ValidateGraphResponse {
  readonly valid: boolean;
  readonly issues: readonly ValidationIssue[];
}

export type ApiBackendKind =
  | 'openai_compatible'
  | 'anthropic_messages'
  | 'gemini_interactions'
  | 'claude_managed'
  | 'gemini_managed';

export interface ModelPricing {
  readonly input_per_million_cents: number;
  readonly output_per_million_cents: number;
}

export interface ApiBackendRecord {
  readonly id: string;
  readonly name: string;
  readonly kind: ApiBackendKind;
  readonly base_url: string | null;
  readonly secret_ref: string | null;
  readonly default_model: string | null;
  readonly models: readonly string[];
  readonly max_concurrent: number;
  readonly daily_spend_cap_cents: number | null;
  readonly pricing: Readonly<Record<string, ModelPricing>>;
  readonly provider_config?: Readonly<Record<string, unknown>>;
  readonly created_at: number;
  readonly updated_at: number;
}

export interface SecretMetadata {
  readonly name: string;
  readonly created_at: number;
  readonly updated_at: number;
}

export interface WorkflowTemplateRecord {
  readonly id: string;
  readonly slug: string;
  readonly name: string;
  readonly description: string;
  readonly graph_json: string;
  readonly schema_version: number;
  readonly builtin: boolean;
  readonly created_at: number;
  readonly updated_at: number;
}

export interface WorkflowPresetRecord {
  readonly id: string;
  readonly name: string;
  readonly description: string;
  readonly nodes: readonly GraphNode[];
  readonly edges: readonly GraphEdge[];
  readonly created_at: number;
  readonly updated_at: number;
}

export interface CreatePresetInput {
  readonly name: string;
  readonly description?: string;
  readonly nodes: readonly GraphNode[];
  readonly edges: readonly GraphEdge[];
}

export interface ProjectWorkflowRecord {
  readonly id: string;
  readonly project_id: string | null;
  readonly template_id: string;
  readonly name: string;
  readonly enabled: boolean;
  readonly pinned_action: boolean;
  readonly agent_callable: boolean;
  readonly params: Readonly<Record<string, unknown>>;
  readonly autonomy: Readonly<Record<string, unknown>>;
  readonly created_at: number;
  readonly updated_at: number;
}

export type WorkflowTriggerKind = 'action' | 'schedule' | 'webhook' | 'github_pr' | 'poll_command' | 'dry_run';
export type WorkflowRunStatus = 'queued' | 'running' | 'waiting_approval' | 'succeeded' | 'failed' | 'cancelled';
export type WorkflowStepStatus =
  | 'pending'
  | 'running'
  | 'waiting_approval'
  | 'succeeded'
  | 'failed'
  | 'skipped'
  | 'cancelled';
export type WorkflowApprovalStatus = 'pending' | 'approved' | 'rejected' | 'expired';

export interface WorkflowRunRecord {
  readonly id: string;
  readonly binding_id: string | null;
  readonly template_id: string;
  readonly project_id: string | null;
  readonly trigger_kind: WorkflowTriggerKind;
  readonly trigger_summary: string;
  readonly trigger_payload: Readonly<Record<string, unknown>>;
  readonly attachments: readonly string[];
  readonly handoff_session_id: string | null;
  readonly dry_run: boolean;
  readonly status: WorkflowRunStatus;
  readonly error_message: string | null;
  readonly graph_snapshot: string;
  readonly total_input_tokens: number;
  readonly total_output_tokens: number;
  readonly est_cost_cents: number;
  readonly started_at: number;
  readonly finished_at: number | null;
}

export interface WorkflowRunStepRecord {
  readonly id: number;
  readonly run_id: string;
  readonly node_id: string;
  readonly node_kind: string;
  readonly attempt: number;
  readonly status: WorkflowStepStatus;
  readonly selected_ports: readonly string[];
  readonly input: unknown;
  readonly output: unknown;
  readonly trace: unknown;
  readonly session_id: string | null;
  readonly turns_used: number;
  readonly input_tokens: number;
  readonly output_tokens: number;
  readonly est_cost_cents: number;
  readonly error_message: string | null;
  readonly started_at: number | null;
  readonly finished_at: number | null;
}

export interface WorkflowApprovalRecord {
  readonly id: string;
  readonly run_id: string;
  readonly step_id: number;
  readonly node_id: string;
  readonly title: string;
  readonly action_kind: string;
  readonly preview: Readonly<Record<string, unknown>>;
  readonly status: WorkflowApprovalStatus;
  readonly edited_payload: Readonly<Record<string, unknown>> | null;
  readonly created_at: number;
  readonly decided_at: number | null;
}

export interface WorkflowRunDetail {
  readonly run: WorkflowRunRecord;
  readonly steps: readonly WorkflowRunStepRecord[];
  readonly approvals: readonly WorkflowApprovalRecord[];
}

export interface WorkflowStatusSummary {
  readonly configured: boolean;
  readonly has_backends: boolean;
  readonly has_bindings: boolean;
  readonly has_runs: boolean;
  readonly has_custom_templates: boolean;
  readonly active_runs: number;
  readonly pending_approvals: number;
  readonly spent_today_cents: number;
  readonly gh_status: 'ready' | 'not_found' | 'not_logged_in' | 'unknown';
  readonly ui_token_required: boolean;
}

export interface UploadedAttachment {
  readonly path: string;
  readonly filename: string;
  readonly size_bytes: number;
  readonly mime_type: string | null;
}

export type WorkflowsSection = 'actions' | 'automations' | 'studio' | 'run';

export type WorkflowServerEvent =
  | { readonly type: 'workflow.run_updated'; readonly run: WorkflowRunRecord }
  | { readonly type: 'workflow.approval_updated'; readonly approval: WorkflowApprovalRecord }
  | {
      readonly type: 'workflow.notification';
      readonly run_id: string;
      readonly title: string;
      readonly message: string;
      readonly tone: string;
    };
