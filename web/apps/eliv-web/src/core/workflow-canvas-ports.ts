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

/** Mirrors Rust `TypeRegistry::can_connect`: exact match, `json` universal sink, and `text` <-> enum coercion. */
export function canConnectTypes(fromType: string, toType: string, catalog: WorkflowCatalogSnapshot | null): boolean {
  if (fromType === toType) return true;
  if (fromType === 'flow' || toType === 'flow') return false;
  if (fromType === 'tool' || toType === 'tool') return false;
  if (fromType === 'skill' || toType === 'skill') return false;
  if (toType === 'json') return true;
  const toDesc = findTypeDescriptor(catalog, toType);
  const fromDesc = findTypeDescriptor(catalog, fromType);
  if (fromType === 'text' && isEnumDescriptor(toDesc)) return true;
  if (isEnumDescriptor(fromDesc) && toType === 'text') return true;
  return false;
}

export function edgeKindForType(typeId: string): EdgeKind {
  if (typeId === 'flow') return 'flow';
  if (typeId === 'tool') return 'tool';
  if (typeId === 'skill') return 'skill';
  return 'data';
}

/** Maps a semantic port type to a Veil CSS custom property for wire & socket coloring. */
export function portColorVar(typeId: string): string {
  switch (typeId) {
    case 'flow':
      return 'var(--vl-ink)';
    case 'tool':
      return 'var(--vl-accent)';
    case 'skill':
      return 'var(--vl-ok)';
    case 'files':
      return 'var(--vl-warn)';
    case 'bool':
      return 'var(--vl-fail)';
    default:
      return 'var(--vl-info)';
  }
}

/** Filters catalog nodes to those offering a compatible socket when dragging a wire into empty canvas. */
export function filterCatalogForConnection(
  catalog: WorkflowCatalogSnapshot | null,
  dragSide: 'from_output' | 'from_input',
  dragTypeId: string,
): readonly NodeDescriptor[] {
  if (catalog === null) return [];
  return catalog.nodes.filter((desc) => {
    if (desc.kind === 'subgraph.input' || desc.kind === 'subgraph.output') return false;
    if (dragSide === 'from_output') {
      return desc.inputs.some((i) => i.mode !== 'policy_static' && canConnectTypes(dragTypeId, i.type_id, catalog));
    }
    return desc.outputs.some((o) => canConnectTypes(o.type_id, dragTypeId, catalog));
  });
}
