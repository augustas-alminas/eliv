import type {
  EdgeKind,
  GraphNode,
  InputMode,
  NodeDescriptor,
  TypeDescriptor,
  WidgetKind,
  WorkflowCatalogSnapshot,
} from './workflow-types';

export interface ResolvedInputPort {
  readonly id: string;
  readonly label: string;
  readonly type_id: string;
  readonly mode: InputMode;
  readonly widget: WidgetKind | null;
  readonly doc: string;
  readonly multi: boolean;
  readonly required: boolean;
  readonly defaultValue?: unknown;
}

export interface ResolvedOutputPort {
  readonly id: string;
  readonly label: string;
  readonly type_id: string;
  readonly doc: string;
}

export type PortSemanticTone = 'ok' | 'warn' | 'fail' | 'info' | 'accent' | null;

export interface NodeColorOption {
  readonly id: string | null;
  readonly label: string;
  readonly swatch: string;
}

/** Curated 2x5 desaturated Veil-friendly node & container tint palette. */
export const NODE_COLOR_PALETTE: readonly NodeColorOption[] = [
  { id: null, label: 'Default', swatch: '#7d7b85' },
  { id: 'rose', label: 'Rose', swatch: '#a86c70' },
  { id: 'terra', label: 'Terra', swatch: '#b08060' },
  { id: 'sage', label: 'Sage', swatch: '#69a67c' },
  { id: 'indigo', label: 'Indigo', swatch: '#7c84ba' },
  { id: 'ice', label: 'Ice', swatch: '#8ba8b8' },
  { id: 'teal', label: 'Teal', swatch: '#6ba8a4' },
  { id: 'plum', label: 'Plum', swatch: '#ad7cb6' },
  { id: 'ochre', label: 'Ochre', swatch: '#c0a46b' },
  { id: 'slate', label: 'Slate', swatch: '#585662' },
];

const NAMED_COLOR_IDS = new Set(NODE_COLOR_PALETTE.map((c) => c.id).filter((id): id is string => id !== null));

/** Normalizes legacy hex colors (e.g. `#6366f1`) or named keys onto the curated palette key. */
export function normalizeNodeColorKey(color: string | null | undefined): string | null {
  if (color === null || color === undefined || color === '') return null;
  if (NAMED_COLOR_IDS.has(color)) return color;
  const lower = color.toLowerCase();
  if (lower.startsWith('#63') || lower.startsWith('#25')) return 'indigo';
  if (lower.startsWith('#7c') || lower.startsWith('#9c')) return 'plum';
  if (lower.startsWith('#0d') || lower.startsWith('#58')) return 'teal';
  if (lower.startsWith('#16')) return 'sage';
  if (lower.startsWith('#d9') || lower.startsWith('#ea')) return 'ochre';
  if (lower.startsWith('#dc') || lower.startsWith('#db')) return 'rose';
  return 'indigo';
}

function isObjectRecord(value: unknown): value is Readonly<Record<string, unknown>> {
  return typeof value === 'object' && value !== null;
}

function isEnumDescriptor(desc: TypeDescriptor | undefined): boolean {
  return desc !== undefined && (desc.kind === 'static_enum' || desc.kind === 'dynamic_enum');
}

export function findNodeDescriptor(catalog: WorkflowCatalogSnapshot | null, kind: string): NodeDescriptor | undefined {
  return catalog?.nodes.find((n) => n.kind === kind);
}

export function findTypeDescriptor(
  catalog: WorkflowCatalogSnapshot | null,
  typeId: string,
): TypeDescriptor | undefined {
  return catalog?.types.find((t) => t.id === typeId);
}

/** Resolves all input ports (including dynamic subgraph boundary inputs) for a graph node. */
export function resolveNodeInputs(
  node: GraphNode,
  catalog: WorkflowCatalogSnapshot | null,
): readonly ResolvedInputPort[] {
  if (node.kind === 'workflow.subgraph' && node.subgraph !== undefined && node.subgraph !== null) {
    return node.subgraph.inputs.map((p) => ({
      id: p.id,
      label: p.label,
      type_id: p.type_id,
      mode: 'wire_only',
      widget: null,
      doc: `Subgraph input (${p.type_id})`,
      multi: p.type_id === 'flow',
      required: false,
    }));
  }
  const desc = findNodeDescriptor(catalog, node.kind);
  if (desc === undefined) return [];
  return desc.inputs.map((inp) => ({
    id: inp.id,
    label: inp.label,
    type_id: inp.type_id,
    mode: inp.mode,
    widget: inp.widget ?? null,
    doc: inp.doc,
    multi: inp.multi,
    required: inp.required,
    defaultValue: inp.default,
  }));
}

function readRouterOutputs(node: GraphNode): readonly ResolvedOutputPort[] {
  const out: ResolvedOutputPort[] = [];
  const branches = node.config['branches'];
  if (Array.isArray(branches)) {
    for (const item of branches) {
      if (isObjectRecord(item) && typeof item['port'] === 'string') {
        const port = item['port'].trim();
        if (port !== '') {
          out.push({ id: port, label: port, type_id: 'flow', doc: `Router branch: ${port}` });
        }
      }
    }
  }
  const def = typeof node.config['default_port'] === 'string' ? node.config['default_port'].trim() : 'default';
  if (def !== '' && !out.some((o) => o.id === def)) {
    out.push({ id: def, label: def, type_id: 'flow', doc: 'Fallback router branch' });
  }
  return out;
}

function readAgentExitPorts(node: GraphNode): readonly ResolvedOutputPort[] {
  const out: ResolvedOutputPort[] = [];
  const raw = node.config['outputs'];
  if (Array.isArray(raw)) {
    for (const item of raw) {
      if (isObjectRecord(item) && typeof item['port'] === 'string') {
        const port = item['port'].trim();
        const rawLabel = item['label'];
        const label = typeof rawLabel === 'string' && rawLabel.trim() !== '' ? rawLabel.trim() : port;
        if (port !== '') {
          out.push({ id: port, label, type_id: 'flow', doc: `Agent exit port: ${label}` });
        }
      }
    }
  }
  if (out.length === 0) {
    out.push({ id: 'done', label: 'Done', type_id: 'flow', doc: 'Default completion exit port' });
  }
  return out;
}

/** Resolves static and dynamic output ports (`logic.router`, `agent` exit ports, `workflow.subgraph`). */
export function resolveNodeOutputs(
  node: GraphNode,
  catalog: WorkflowCatalogSnapshot | null,
): readonly ResolvedOutputPort[] {
  if (node.kind === 'workflow.subgraph' && node.subgraph !== undefined && node.subgraph !== null) {
    return node.subgraph.outputs.map((p) => ({
      id: p.id,
      label: p.label,
      type_id: p.type_id,
      doc: `Subgraph output (${p.type_id})`,
    }));
  }
  const desc = findNodeDescriptor(catalog, node.kind);
  if (desc === undefined) return [];
  const base: ResolvedOutputPort[] = desc.outputs.map((o) => ({
    id: o.id,
    label: o.label,
    type_id: o.type_id,
    doc: o.doc,
  }));
  if (desc.dynamic_outputs === 'router_branches') return [...readRouterOutputs(node), ...base];
  if (desc.dynamic_outputs === 'agent_exit_ports') return [...readAgentExitPorts(node), ...base];
  return base;
}

/** True if a flow output port on this node kind should render as a colored branch pill. */
export function isBranchFlowPort(nodeKind: string, portTypeId: string): boolean {
  if (portTypeId !== 'flow') return false;
  return (
    nodeKind === 'agent' ||
    nodeKind === 'logic.router' ||
    nodeKind === 'logic.if_bool' ||
    nodeKind === 'action.command' ||
    nodeKind === 'action.http' ||
    nodeKind === 'gate.approval'
  );
}

/** Semantic Veil tone for branching flow exit ports (`approve`, `fail`, `needs_fix`, `docs_only`, etc.). */
export function portSemanticTone(portId: string, portTypeId: string): PortSemanticTone {
  if (portTypeId !== 'flow') return null;
  const p = portId.toLowerCase();
  if (p === 'pass' || p === 'approve' || p === 'approved' || p === 'ready' || p === 'true' || p === 'ok') {
    return 'ok';
  }
  if (p === 'fail' || p === 'error' || p === 'reject' || p === 'rejected' || p === 'false') {
    return 'fail';
  }
  if (
    p === 'needs_fix' ||
    p === 'request_changes' ||
    p === 'escalate' ||
    p === 'flaky' ||
    p === 'handoff' ||
    p === 'needs_review'
  ) {
    return 'warn';
  }
  if (p === 'info_only' || p === 'docs_only' || p === 'default') {
    return 'info';
  }
  return 'accent';
}

/** True when `fromType` matches `toType` directly (exact match or text <-> enum), without widening into `json`. */
export function matchesPortTypeStrictly(
  fromType: string,
  toType: string,
  catalog: WorkflowCatalogSnapshot | null,
): boolean {
  if (fromType === toType) return true;
  if (fromType === 'flow' || toType === 'flow') return false;
  if (fromType === 'tool' || toType === 'tool') return false;
  if (fromType === 'skill' || toType === 'skill') return false;
  const toDesc = findTypeDescriptor(catalog, toType);
  const fromDesc = findTypeDescriptor(catalog, fromType);
  if (fromType === 'text' && isEnumDescriptor(toDesc)) return true;
  if (isEnumDescriptor(fromDesc) && toType === 'text') return true;
  return false;
}

/** Mirrors Rust `TypeRegistry::can_connect`: exact match, `json` universal sink, and `text` <-> enum coercion. */
export function canConnectTypes(fromType: string, toType: string, catalog: WorkflowCatalogSnapshot | null): boolean {
  if (matchesPortTypeStrictly(fromType, toType, catalog)) return true;
  if (fromType === 'flow' || toType === 'flow') return false;
  if (fromType === 'tool' || toType === 'tool') return false;
  if (fromType === 'skill' || toType === 'skill') return false;
  return toType === 'json';
}

export function edgeKindForType(typeId: string): EdgeKind {
  if (typeId === 'flow') return 'flow';
  if (typeId === 'tool') return 'tool';
  if (typeId === 'skill') return 'skill';
  return 'data';
}

/** Maps a semantic port type (and optional branch tone) to an authentic Veil CSS token. */
export function portColorVar(typeId: string, tone: PortSemanticTone = null): string {
  if (typeId === 'flow') {
    if (tone === 'ok') return 'var(--vl-ok-dot)';
    if (tone === 'warn') return 'var(--vl-warn-dot)';
    if (tone === 'fail') return 'var(--vl-fail-dot)';
    if (tone === 'info') return 'var(--vl-info-dot)';
    if (tone === 'accent') return 'var(--vl-accent-edge)';
    return 'var(--vl-ink-2)';
  }
  switch (typeId) {
    case 'tool':
    case 'text':
      return 'var(--vl-info-dot)';
    case 'skill':
    case 'number':
      return 'var(--vl-accent-edge)';
    case 'files':
    case 'json':
      return 'var(--vl-warn-dot)';
    case 'bool':
      return 'var(--vl-ok-dot)';
    default:
      return 'var(--vl-info-dot)';
  }
}

function isSourceOnlyNode(kind: string): boolean {
  return kind.startsWith('trigger.') || kind.includes('.trigger.') || kind.startsWith('primitive.');
}

/** Filters catalog nodes to those directly accepting/producing the dragged wire type. */
export function filterCatalogForConnection(
  catalog: WorkflowCatalogSnapshot | null,
  dragSide: 'from_output' | 'from_input',
  dragTypeId: string,
): readonly NodeDescriptor[] {
  if (catalog === null) return [];
  return catalog.nodes.filter((desc) => {
    if (desc.deprecated === true || desc.kind === 'subgraph.input' || desc.kind === 'subgraph.output') return false;
    if (dragSide === 'from_output') {
      if (isSourceOnlyNode(desc.kind)) return false;
      return desc.inputs.some(
        (i) => i.mode !== 'policy_static' && matchesPortTypeStrictly(dragTypeId, i.type_id, catalog),
      );
    }
    if (dragTypeId === 'json') {
      return desc.outputs.some((o) => canConnectTypes(o.type_id, dragTypeId, catalog));
    }
    return desc.outputs.some((o) => matchesPortTypeStrictly(o.type_id, dragTypeId, catalog));
  });
}

/** Finds the best compatible port ID on a newly added node to auto-connect a dropped wire. */
export function findCompatiblePortId(
  node: GraphNode,
  dragSide: 'from_output' | 'from_input',
  dragTypeId: string,
  catalog: WorkflowCatalogSnapshot | null,
): string | null {
  if (dragSide === 'from_output') {
    const ins = resolveNodeInputs(node, catalog).filter((i) => i.mode !== 'policy_static');
    const strictWire = ins.find(
      (i) => i.mode === 'wire_only' && matchesPortTypeStrictly(dragTypeId, i.type_id, catalog),
    );
    if (strictWire !== undefined) return strictWire.id;
    const strictAny = ins.find((i) => matchesPortTypeStrictly(dragTypeId, i.type_id, catalog));
    if (strictAny !== undefined) return strictAny.id;
    const coercedWire = ins.find((i) => i.mode === 'wire_only' && canConnectTypes(dragTypeId, i.type_id, catalog));
    if (coercedWire !== undefined) return coercedWire.id;
    return ins.find((i) => canConnectTypes(dragTypeId, i.type_id, catalog))?.id ?? null;
  }
  const outs = resolveNodeOutputs(node, catalog);
  const strict = outs.find((o) => matchesPortTypeStrictly(o.type_id, dragTypeId, catalog));
  if (strict !== undefined) return strict.id;
  return outs.find((o) => canConnectTypes(o.type_id, dragTypeId, catalog))?.id ?? null;
}
