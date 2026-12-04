/* oxlint-disable prefer-readonly-parameter-types -- ReadonlySet inputs are never mutated */
import { canConnectTypes, edgeKindForType, resolveNodeInputs, resolveNodeOutputs } from './workflow-canvas-ports';
import type {
  GraphEdge,
  GraphNode,
  NodeDescriptor,
  NodeGroup,
  NodeState,
  WorkflowCatalogSnapshot,
  WorkflowGraph,
} from './workflow-types';

export interface GraphClipboard {
  readonly nodes: readonly GraphNode[];
  readonly edges: readonly GraphEdge[];
}

export class GraphHistory {
  #past: WorkflowGraph[] = [];
  #future: WorkflowGraph[] = [];
  readonly #maxDepth: number;

  constructor(maxDepth = 50) {
    this.#maxDepth = maxDepth;
  }

  get canUndo(): boolean {
    return this.#past.length > 0;
  }

  get canRedo(): boolean {
    return this.#future.length > 0;
  }

  push(snapshot: WorkflowGraph): void {
    this.#past.push(cloneGraph(snapshot));
    if (this.#past.length > this.#maxDepth) this.#past.shift();
    this.#future = [];
  }

  undo(current: WorkflowGraph): WorkflowGraph | null {
    const prev = this.#past.pop();
    if (prev === undefined) return null;
    this.#future.push(cloneGraph(current));
    return prev;
  }

  redo(current: WorkflowGraph): WorkflowGraph | null {
    const next = this.#future.pop();
    if (next === undefined) return null;
    this.#past.push(cloneGraph(current));
    return next;
  }

  clear(): void {
    this.#past = [];
    this.#future = [];
  }
}

export function cloneGraph(graph: WorkflowGraph): WorkflowGraph {
  /* oxlint-disable-next-line typescript/no-unsafe-type-assertion -- deep JSON clone of WorkflowGraph */
  return JSON.parse(JSON.stringify(graph)) as WorkflowGraph;
}

function isObject(value: unknown): value is Readonly<Record<string, unknown>> {
  return typeof value === 'object' && value !== null;
}

export function parseGraphJson(raw: string): WorkflowGraph | null {
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!isObject(parsed) || !Array.isArray(parsed['nodes']) || !Array.isArray(parsed['edges'])) return null;
    /* oxlint-disable-next-line typescript/no-unsafe-type-assertion -- validated WorkflowGraph shape */
    const g = parsed as unknown as WorkflowGraph;
    return {
      schema_version: g.schema_version ?? 1,
      id: g.id ?? 'workflow',
      name: g.name ?? 'Untitled Workflow',
      description: g.description ?? '',
      groups: Array.isArray(g.groups) ? g.groups : [],
      nodes: g.nodes,
      edges: g.edges,
    };
  } catch {
    return null;
  }
}

export function makeUniqueId(prefix: string, existing: ReadonlySet<string>): string {
  let n = 1;
  while (existing.has(`${prefix}_${String(n)}`)) n += 1;
  return `${prefix}_${String(n)}`;
}

export function createNodeFromDescriptor(
  desc: NodeDescriptor,
  x: number,
  y: number,
  existingIds: ReadonlySet<string>,
): GraphNode {
  const prefix = desc.kind.replaceAll('.', '_');
  const id = makeUniqueId(prefix, existingIds);
  const config: Record<string, unknown> = {};
  for (const inp of desc.inputs) {
    if (inp.default !== undefined) config[inp.id] = inp.default;
  }
  return {
    id,
    kind: desc.kind,
    label: desc.label,
    config,
    state: 'normal',
    pinned: false,
    collapsed: false,
    color: null,
    subgraph: null,
    ui: { x, y },
  };
}

function wouldCreateCycle(edges: readonly GraphEdge[], from: string, to: string): boolean {
  if (from === to) return true;
  const stack = [to];
  const visited = new Set<string>();
  while (stack.length > 0) {
    const cur = stack.pop();
    if (cur === undefined || visited.has(cur)) continue;
    visited.add(cur);
    if (cur === from) return true;
    for (const e of edges) {
      if (e.from === cur) stack.push(e.to);
    }
  }
  return false;
}

/** Connects two sockets if type-compatible, non-cyclic, and target input is not `policy_static`. */
export function connectGraphPorts(
  graph: WorkflowGraph,
  fromNodeId: string,
  fromPortId: string,
  toNodeId: string,
  toPortId: string,
  catalog: WorkflowCatalogSnapshot | null,
): { readonly graph: WorkflowGraph; readonly error: string | null } {
  const srcNode = graph.nodes.find((n) => n.id === fromNodeId);
  const dstNode = graph.nodes.find((n) => n.id === toNodeId);
  if (srcNode === undefined || dstNode === undefined) {
    return { graph, error: 'Source or target node not found' };
  }
  const srcPort = resolveNodeOutputs(srcNode, catalog).find((p) => p.id === fromPortId);
  const dstPort = resolveNodeInputs(dstNode, catalog).find((p) => p.id === toPortId);
  if (srcPort === undefined || dstPort === undefined) return { graph, error: 'Port not found on node' };
  if (dstPort.mode === 'policy_static') {
    return { graph, error: `Security policy field '${dstPort.label}' cannot be wired` };
  }
  if (!canConnectTypes(srcPort.type_id, dstPort.type_id, catalog)) {
    return { graph, error: `Incompatible types: ${srcPort.type_id} -> ${dstPort.type_id}` };
  }
  if (wouldCreateCycle(graph.edges, fromNodeId, toNodeId)) {
    return { graph, error: 'Connection would introduce a cycle' };
  }
  const duplicate = graph.edges.some(
    (e) => e.from === fromNodeId && e.from_port === fromPortId && e.to === toNodeId && e.to_port === toPortId,
  );
  if (duplicate) return { graph, error: null };

  const filteredEdges = dstPort.multi
    ? graph.edges
    : graph.edges.filter((e) => !(e.to === toNodeId && e.to_port === toPortId));
  const id = makeUniqueId('e', new Set(filteredEdges.map((e) => e.id)));
  const edge: GraphEdge = {
    id,
    kind: edgeKindForType(srcPort.type_id),
    from: fromNodeId,
    from_port: fromPortId,
    to: toNodeId,
    to_port: toPortId,
  };
  return { graph: { ...graph, edges: [...filteredEdges, edge] }, error: null };
}

export function deleteSelectionFromGraph(
  graph: WorkflowGraph,
  nodeIds: ReadonlySet<string>,
  groupIds: ReadonlySet<string>,
  edgeIds: ReadonlySet<string>,
): WorkflowGraph {
  return {
    ...graph,
    nodes: graph.nodes.filter((n) => !nodeIds.has(n.id)),
    groups: graph.groups.filter((g) => !groupIds.has(g.id)),
    edges: graph.edges.filter((e) => !edgeIds.has(e.id) && !nodeIds.has(e.from) && !nodeIds.has(e.to)),
  };
}

export function setSelectionNodeState(
  graph: WorkflowGraph,
  nodeIds: ReadonlySet<string>,
  groupIds: ReadonlySet<string>,
  state: NodeState,
): WorkflowGraph {
  return {
    ...graph,
    nodes: graph.nodes.map((n) => (nodeIds.has(n.id) ? { ...n, state } : n)),
    groups: graph.groups.map((g) => (groupIds.has(g.id) ? { ...g, state, bypassed: state === 'bypass' } : g)),
  };
}

export function groupSelectionIntoContainer(
  graph: WorkflowGraph,
  nodeIds: ReadonlySet<string>,
  title = 'Group',
): { readonly graph: WorkflowGraph; readonly groupId: string | null } {
  const chosen = graph.nodes.filter((n) => nodeIds.has(n.id));
  if (chosen.length === 0) return { graph, groupId: null };
  let minX = Number.POSITIVE_INFINITY;
  let minY = Number.POSITIVE_INFINITY;
  let maxX = Number.NEGATIVE_INFINITY;
  let maxY = Number.NEGATIVE_INFINITY;
  for (const n of chosen) {
    minX = Math.min(minX, n.ui.x);
    minY = Math.min(minY, n.ui.y);
    maxX = Math.max(maxX, n.ui.x + (n.ui.width ?? 256));
    maxY = Math.max(maxY, n.ui.y + (n.ui.height ?? 140));
  }
  const groupId = makeUniqueId('grp', new Set(graph.groups.map((g) => g.id)));
  const group: NodeGroup = {
    id: groupId,
    title,
    x: minX - 28,
    y: minY - 44,
    width: maxX - minX + 56,
    height: maxY - minY + 72,
    tone: 'accent',
    color: null,
    state: 'normal',
    pinned: false,
    bypassed: false,
  };
  return { graph: { ...graph, groups: [...graph.groups, group] }, groupId };
}

export function copyGraphSelection(graph: WorkflowGraph, nodeIds: ReadonlySet<string>): GraphClipboard {
  const nodes = graph.nodes.filter((n) => nodeIds.has(n.id));
  const edges = graph.edges.filter((e) => nodeIds.has(e.from) && nodeIds.has(e.to));
  return { nodes: cloneGraph({ ...graph, nodes, edges, groups: [] }).nodes, edges };
}

export function pasteGraphClipboard(
  graph: WorkflowGraph,
  clip: GraphClipboard,
  offset = 36,
): { readonly graph: WorkflowGraph; readonly pastedIds: readonly string[] } {
  if (clip.nodes.length === 0) return { graph, pastedIds: [] };
  const takenNodes = new Set(graph.nodes.map((n) => n.id));
  const takenEdges = new Set(graph.edges.map((e) => e.id));
  const idMap = new Map<string, string>();
  const addedNodes: GraphNode[] = [];

  for (const n of clip.nodes) {
    const nextId = makeUniqueId(n.id, takenNodes);
    takenNodes.add(nextId);
    idMap.set(n.id, nextId);
    addedNodes.push({ ...n, id: nextId, ui: { ...n.ui, x: n.ui.x + offset, y: n.ui.y + offset } });
  }
  const addedEdges: GraphEdge[] = clip.edges.flatMap((e) => {
    const from = idMap.get(e.from);
    const to = idMap.get(e.to);
    if (from === undefined || to === undefined) return [];
    const nextId = makeUniqueId('e', takenEdges);
    takenEdges.add(nextId);
    return [{ ...e, id: nextId, from, to }];
  });

  return {
    graph: { ...graph, nodes: [...graph.nodes, ...addedNodes], edges: [...graph.edges, ...addedEdges] },
    pastedIds: addedNodes.map((n) => n.id),
  };
}
