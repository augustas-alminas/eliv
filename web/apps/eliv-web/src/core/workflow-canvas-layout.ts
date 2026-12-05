/* oxlint-disable prefer-readonly-parameter-types -- pure graph layout & preset helpers */
import { DEFAULT_NODE_WIDTH, estimateNodeSize, nodesInsideGroup, snapValue } from './workflow-canvas-geometry';
import { findNodeDescriptor, resolveNodeInputs, resolveNodeOutputs } from './workflow-canvas-ports';
import type {
  GraphEdge,
  GraphNode,
  NodeGroup,
  WorkflowCatalogSnapshot,
  WorkflowGraph,
  WorkflowPresetRecord,
} from './workflow-types';

const COL_GAP = 84;
const ROW_GAP = 44;
const CAP_GAP = 24;
const GROUP_PAD_X = 24;
const GROUP_PAD_TOP = 40;
const GROUP_PAD_BOTTOM = 24;

export interface AutoLayoutOptions {
  readonly onlyNodeIds?: ReadonlySet<string> | undefined;
  readonly snap?: boolean | undefined;
}

interface SizeBox {
  readonly width: number;
  readonly height: number;
}

interface LayoutContext {
  readonly movableIds: ReadonlySet<string>;
  readonly sizes: ReadonlyMap<string, SizeBox>;
  readonly nodeById: ReadonlyMap<string, GraphNode>;
}

function measureNodes(nodes: readonly GraphNode[], catalog: WorkflowCatalogSnapshot | null): Map<string, SizeBox> {
  const sizes = new Map<string, SizeBox>();
  for (const node of nodes) {
    const ins = resolveNodeInputs(node, catalog).length;
    const outs = resolveNodeOutputs(node, catalog).length;
    sizes.set(node.id, estimateNodeSize(node, ins, outs));
  }
  return sizes;
}

function isCapabilityNode(
  node: GraphNode,
  edges: readonly GraphEdge[],
  catalog: WorkflowCatalogSnapshot | null,
): boolean {
  const desc = findNodeDescriptor(catalog, node.kind);
  if (desc?.role === 'tool') return true;
  const out = edges.filter((e) => e.from === node.id);
  return out.length > 0 && out.every((e) => e.kind === 'tool' || e.kind === 'skill');
}

function partitionCapabilities(
  movable: readonly GraphNode[],
  edges: readonly GraphEdge[],
  catalog: WorkflowCatalogSnapshot | null,
  movableIds: ReadonlySet<string>,
): {
  readonly pipeline: readonly GraphNode[];
  readonly attachedCaps: ReadonlyMap<string, readonly GraphNode[]>;
} {
  const pipeline: GraphNode[] = [];
  const attached = new Map<string, GraphNode[]>();
  for (const node of movable) {
    if (!isCapabilityNode(node, edges, catalog)) {
      pipeline.push(node);
      continue;
    }
    const targets = edges
      .filter((e) => e.from === node.id && (e.kind === 'tool' || e.kind === 'skill') && movableIds.has(e.to))
      .map((e) => e.to);
    const primaryTarget = targets[0];
    if (primaryTarget === undefined) {
      pipeline.push(node);
    } else {
      const list = attached.get(primaryTarget) ?? [];
      list.push(node);
      attached.set(primaryTarget, list);
    }
  }
  return { pipeline, attachedCaps: attached };
}

function buildPipelineAdjacency(
  pipelineIds: ReadonlySet<string>,
  edges: readonly GraphEdge[],
): { readonly preds: Map<string, string[]>; readonly succs: Map<string, string[]> } {
  const preds = new Map<string, string[]>();
  const succs = new Map<string, string[]>();
  for (const id of pipelineIds) {
    preds.set(id, []);
    succs.set(id, []);
  }
  for (const edge of edges) {
    if (edge.kind === 'tool' || edge.kind === 'skill') continue;
    if (!pipelineIds.has(edge.from) || !pipelineIds.has(edge.to) || edge.from === edge.to) continue;
    preds.get(edge.to)?.push(edge.from);
    succs.get(edge.from)?.push(edge.to);
  }
  return { preds, succs };
}

function assignColumns(
  pipeline: readonly GraphNode[],
  preds: ReadonlyMap<string, readonly string[]>,
): Map<string, number> {
  const cols = new Map<string, number>();
  const state = new Map<string, 'visiting' | 'done'>();

  function visit(id: string): number {
    const existing = cols.get(id);
    if (existing !== undefined) return existing;
    if (state.get(id) === 'visiting') return 0;
    state.set(id, 'visiting');
    let maxPred = -1;
    for (const p of preds.get(id) ?? []) {
      maxPred = Math.max(maxPred, visit(p));
    }
    const col = maxPred + 1;
    cols.set(id, col);
    state.set(id, 'done');
    return col;
  }

  for (const node of pipeline) visit(node.id);
  return cols;
}

function barycenterOrder(
  columns: Map<number, GraphNode[]>,
  preds: ReadonlyMap<string, readonly string[]>,
  succs: ReadonlyMap<string, readonly string[]>,
): void {
  const colIndices = [...columns.keys()].toSorted((a, b) => a - b);
  const rankOf = new Map<string, number>();
  const syncRanks = (): void => {
    for (const col of colIndices) {
      const list = columns.get(col) ?? [];
      for (let idx = 0; idx < list.length; idx += 1) {
        const item = list[idx];
        if (item !== undefined) rankOf.set(item.id, idx);
      }
    }
  };
  for (const col of colIndices) {
    const sorted = (columns.get(col) ?? []).toSorted((a, b) => a.ui.y - b.ui.y || a.id.localeCompare(b.id));
    columns.set(col, sorted);
  }
  syncRanks();

  const sortByNeighbors = (col: number, neighbors: ReadonlyMap<string, readonly string[]>): void => {
    const list = columns.get(col);
    if (list === undefined || list.length <= 1) return;
    const score = (node: GraphNode): number => {
      const linked = neighbors.get(node.id) ?? [];
      if (linked.length === 0) return rankOf.get(node.id) ?? 0;
      const sum = linked.reduce((acc, id) => acc + (rankOf.get(id) ?? 0), 0);
      return sum / linked.length;
    };
    columns.set(
      col,
      list.toSorted((a, b) => score(a) - score(b) || a.ui.y - b.ui.y || a.id.localeCompare(b.id)),
    );
    syncRanks();
  };

  for (let pass = 0; pass < 2; pass += 1) {
    for (const col of colIndices) sortByNeighbors(col, preds);
    for (let i = colIndices.length - 1; i >= 0; i -= 1) {
      const col = colIndices[i];
      if (col !== undefined) sortByNeighbors(col, succs);
    }
  }
}

function stackHeightWithCaps(
  node: GraphNode,
  sizes: ReadonlyMap<string, SizeBox>,
  attachedCaps: ReadonlyMap<string, readonly GraphNode[]>,
): number {
  let total = sizes.get(node.id)?.height ?? 96;
  const caps = attachedCaps.get(node.id) ?? [];
  for (const cap of caps) {
    total += CAP_GAP + (sizes.get(cap.id)?.height ?? 72);
  }
  return total;
}

function computePositions(
  columns: ReadonlyMap<number, readonly GraphNode[]>,
  attachedCaps: ReadonlyMap<string, readonly GraphNode[]>,
  sizes: ReadonlyMap<string, SizeBox>,
  originX: number,
  originY: number,
  snap: boolean,
): Map<string, { readonly x: number; readonly y: number }> {
  const placed = new Map<string, { readonly x: number; readonly y: number }>();
  const colIndices = [...columns.keys()].toSorted((a, b) => a - b);
  let cursorX = originX;

  for (const col of colIndices) {
    const list = columns.get(col) ?? [];
    let colWidth = DEFAULT_NODE_WIDTH;
    for (const node of list) {
      colWidth = Math.max(colWidth, sizes.get(node.id)?.width ?? DEFAULT_NODE_WIDTH);
      for (const cap of attachedCaps.get(node.id) ?? []) {
        colWidth = Math.max(colWidth, sizes.get(cap.id)?.width ?? DEFAULT_NODE_WIDTH);
      }
    }
    let cursorY = originY;
    for (const node of list) {
      const nx = snap ? snapValue(cursorX) : Math.round(cursorX);
      const ny = snap ? snapValue(cursorY) : Math.round(cursorY);
      placed.set(node.id, { x: nx, y: ny });
      let capY = cursorY + (sizes.get(node.id)?.height ?? 96) + CAP_GAP;
      for (const cap of attachedCaps.get(node.id) ?? []) {
        placed.set(cap.id, {
          x: snap ? snapValue(cursorX) : Math.round(cursorX),
          y: snap ? snapValue(capY) : Math.round(capY),
        });
        capY += (sizes.get(cap.id)?.height ?? 72) + CAP_GAP;
      }
      cursorY += stackHeightWithCaps(node, sizes, attachedCaps) + ROW_GAP;
    }
    cursorX += colWidth + COL_GAP;
  }
  return placed;
}

function refitGroups(
  groups: readonly NodeGroup[],
  prevNodes: readonly GraphNode[],
  nextNodes: readonly GraphNode[],
  ctx: LayoutContext,
  snap: boolean,
): readonly NodeGroup[] {
  const nextById = new Map(nextNodes.map((n) => [n.id, n]));
  return groups.map((group) => {
    const memberIds = nodesInsideGroup(group, prevNodes);
    if (memberIds.length === 0 || !memberIds.some((id) => ctx.movableIds.has(id))) return group;
    let minX = Number.POSITIVE_INFINITY;
    let minY = Number.POSITIVE_INFINITY;
    let maxX = Number.NEGATIVE_INFINITY;
    let maxY = Number.NEGATIVE_INFINITY;
    for (const id of memberIds) {
      const node = nextById.get(id);
      if (node === undefined) continue;
      const box = ctx.sizes.get(id) ?? { width: DEFAULT_NODE_WIDTH, height: 96 };
      minX = Math.min(minX, node.ui.x);
      minY = Math.min(minY, node.ui.y);
      maxX = Math.max(maxX, node.ui.x + box.width);
      maxY = Math.max(maxY, node.ui.y + box.height);
    }
    if (!Number.isFinite(minX)) return group;
    const gx = snap ? snapValue(minX - GROUP_PAD_X) : Math.round(minX - GROUP_PAD_X);
    const gy = snap ? snapValue(minY - GROUP_PAD_TOP) : Math.round(minY - GROUP_PAD_TOP);
    const gw = Math.max(220, Math.round(maxX - gx + GROUP_PAD_X));
    const gh = Math.max(140, Math.round(maxY - gy + GROUP_PAD_BOTTOM));
    return { ...group, x: gx, y: gy, width: gw, height: gh };
  });
}

/**
 * Pure Sugiyama-style layered auto-layout for a workflow DAG.
 * Keeps `pinned` nodes fixed, tucks tool/skill nodes beneath their target agents,
 * preserves the movable bounding-box origin, and refits enclosing containers.
 */
export function autoLayoutWorkflowGraph(
  graph: WorkflowGraph,
  catalog: WorkflowCatalogSnapshot | null,
  options?: AutoLayoutOptions,
): WorkflowGraph {
  const onlyIds = options?.onlyNodeIds;
  const snap = options?.snap !== false;
  const movable = graph.nodes.filter((n) => !n.pinned && (onlyIds === undefined || onlyIds.has(n.id)));
  if (movable.length === 0) return graph;

  const movableIds = new Set(movable.map((n) => n.id));
  const sizes = measureNodes(graph.nodes, catalog);
  const { pipeline, attachedCaps } = partitionCapabilities(movable, graph.edges, catalog, movableIds);
  const pipelineIds = new Set(pipeline.map((n) => n.id));
  const { preds, succs } = buildPipelineAdjacency(pipelineIds, graph.edges);
  const colOf = assignColumns(pipeline, preds);

  const columns = new Map<number, GraphNode[]>();
  for (const node of pipeline) {
    const c = colOf.get(node.id) ?? 0;
    const list = columns.get(c) ?? [];
    list.push(node);
    columns.set(c, list);
  }
  barycenterOrder(columns, preds, succs);

  const originX = Math.min(...movable.map((n) => n.ui.x));
  const originY = Math.min(...movable.map((n) => n.ui.y));
  const placed = computePositions(columns, attachedCaps, sizes, originX, originY, snap);

  const nextNodes = graph.nodes.map((node) => {
    const pos = placed.get(node.id);
    if (pos === undefined) return node;
    return { ...node, ui: { ...node.ui, x: pos.x, y: pos.y } };
  });
  const ctx: LayoutContext = {
    movableIds,
    sizes,
    nodeById: new Map(graph.nodes.map((n) => [n.id, n])),
  };
  const nextGroups = refitGroups(graph.groups, graph.nodes, nextNodes, ctx, snap);
  return { ...graph, nodes: nextNodes, groups: nextGroups };
}

/** Extracts selected nodes + internal edges normalized around `(0, 0)` for saving as a reusable preset. */
export function extractPresetPayload(
  graph: WorkflowGraph,
  selectedNodeIds: ReadonlySet<string>,
): { readonly nodes: readonly GraphNode[]; readonly edges: readonly GraphEdge[] } | null {
  const picked = graph.nodes.filter((n) => selectedNodeIds.has(n.id));
  if (picked.length === 0) return null;
  const minX = Math.min(...picked.map((n) => n.ui.x));
  const minY = Math.min(...picked.map((n) => n.ui.y));
  const pickedIds = new Set(picked.map((n) => n.id));
  const nodes: GraphNode[] = [];
  for (const n of picked) {
    nodes.push({
      ...n,
      ui: { ...n.ui, x: Math.round(n.ui.x - minX), y: Math.round(n.ui.y - minY) },
    });
  }
  const edges = graph.edges.filter((e) => pickedIds.has(e.from) && pickedIds.has(e.to));
  return { nodes, edges };
}

function allocateUniqueId(prefix: string, used: Set<string>): string {
  const base = prefix.replaceAll(/[^a-zA-Z0-9_-]/gu, '_').slice(0, 24) || 'node';
  let idx = 1;
  let candidate = `${base}_${String(idx)}`;
  while (used.has(candidate)) {
    idx += 1;
    candidate = `${base}_${String(idx)}`;
  }
  used.add(candidate);
  return candidate;
}

/** Inserts a saved node preset/snippet onto the canvas with freshly remapped node and edge IDs. */
export function insertPresetIntoGraph(
  graph: WorkflowGraph,
  preset: WorkflowPresetRecord,
  worldPos: { readonly x: number; readonly y: number },
  snap = true,
): { readonly graph: WorkflowGraph; readonly insertedNodeIds: readonly string[] } {
  const usedNodes = new Set(graph.nodes.map((n) => n.id));
  const usedEdges = new Set(graph.edges.map((e) => e.id));
  const idMap = new Map<string, string>();
  const insertedNodeIds: string[] = [];

  const nextNodes: GraphNode[] = [...graph.nodes];
  for (const raw of preset.nodes) {
    const newId = allocateUniqueId(raw.id, usedNodes);
    idMap.set(raw.id, newId);
    insertedNodeIds.push(newId);
    const nx = worldPos.x + raw.ui.x;
    const ny = worldPos.y + raw.ui.y;
    nextNodes.push({
      ...raw,
      id: newId,
      ui: {
        ...raw.ui,
        x: snap ? snapValue(nx) : Math.round(nx),
        y: snap ? snapValue(ny) : Math.round(ny),
      },
    });
  }

  const nextEdges: GraphEdge[] = [...graph.edges];
  for (const edge of preset.edges) {
    const from = idMap.get(edge.from);
    const to = idMap.get(edge.to);
    if (from === undefined || to === undefined) continue;
    nextEdges.push({
      ...edge,
      id: allocateUniqueId('e', usedEdges),
      from,
      to,
    });
  }

  return {
    graph: { ...graph, nodes: nextNodes, edges: nextEdges },
    insertedNodeIds,
  };
}
