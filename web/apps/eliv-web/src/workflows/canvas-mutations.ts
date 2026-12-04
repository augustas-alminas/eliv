/* oxlint-disable prefer-readonly-parameter-types -- canvas graph transformation helpers */
import {
  connectGraphPorts,
  createNodeFromDescriptor,
  DEFAULT_NODE_WIDTH,
  findCompatiblePortId,
  nodeBounds,
  nodesInsideGroup,
  rectsIntersect,
  resolveNodeInputs,
  resolveNodeOutputs,
  snapPoint,
  type CanvasPoint,
  type CanvasRect,
  type GraphNode,
  type NodeDescriptor,
  type WorkflowCatalogSnapshot,
  type WorkflowGraph,
} from '$core';
export interface WireDragState {
  readonly side: 'from_output' | 'from_input';
  readonly nodeId: string;
  readonly portId: string;
  readonly typeId: string;
  readonly startWorld: CanvasPoint;
  readonly cursorWorld: CanvasPoint;
}

export interface HoveredSocketTip {
  readonly side: 'input' | 'output';
  readonly label: string;
  readonly typeId: string;
  readonly screenX: number;
  readonly screenY: number;
}

export interface CanvasDragState {
  readonly startWorld: CanvasPoint;
  readonly nodeOrigins: ReadonlyMap<string, CanvasPoint>;
  readonly groupOrigins: ReadonlyMap<string, CanvasPoint>;
  readonly snapshotPushed: boolean;
}

export interface CanvasResizeState {
  readonly kind: 'node' | 'group';
  readonly id: string;
  readonly startWorld: CanvasPoint;
  readonly origW: number;
  readonly origH: number;
  readonly snapshotPushed: boolean;
}

export function resolveWireDropConnection(
  drag: WireDragState,
  targetSide: 'input' | 'output',
  targetNodeId: string,
  targetPortId: string,
  graph: WorkflowGraph,
  catalog: WorkflowCatalogSnapshot | null,
): { readonly graph: WorkflowGraph; readonly error: string | null } {
  if (drag.side === 'from_output' && targetSide === 'input') {
    return connectGraphPorts(graph, drag.nodeId, drag.portId, targetNodeId, targetPortId, catalog);
  }
  if (drag.side === 'from_input' && targetSide === 'output') {
    return connectGraphPorts(graph, targetNodeId, targetPortId, drag.nodeId, drag.portId, catalog);
  }
  return { graph, error: 'Connect an output port to an input port' };
}

export function buildAddedNodeGraph(
  graph: WorkflowGraph,
  desc: NodeDescriptor,
  worldPos: CanvasPoint,
  snapToGrid: boolean,
  pendingWire: WireDragState | null,
  catalog: WorkflowCatalogSnapshot | null,
): { readonly graph: WorkflowGraph; readonly node: GraphNode } {
  const offsetX = pendingWire?.side === 'from_input' ? worldPos.x - DEFAULT_NODE_WIDTH : worldPos.x;
  const pos = snapPoint({ x: offsetX, y: worldPos.y - 24 }, snapToGrid);
  const node = createNodeFromDescriptor(desc, pos.x, pos.y, new Set(graph.nodes.map((n) => n.id)));
  let nextGraph: WorkflowGraph = { ...graph, nodes: [...graph.nodes, node] };
  if (pendingWire !== null) {
    const targetPort = findCompatiblePortId(node, pendingWire.side, pendingWire.typeId, catalog);
    if (targetPort !== null) {
      const res =
        pendingWire.side === 'from_output'
          ? connectGraphPorts(nextGraph, pendingWire.nodeId, pendingWire.portId, node.id, targetPort, catalog)
          : connectGraphPorts(nextGraph, node.id, targetPort, pendingWire.nodeId, pendingWire.portId, catalog);
      if (res.error === null) nextGraph = res.graph;
    }
  }
  return { graph: nextGraph, node };
}

export function patchNodeConfigInGraph(
  graph: WorkflowGraph,
  nodeId: string,
  key: string,
  value: unknown,
): WorkflowGraph {
  const nextNodes: GraphNode[] = [];
  for (const n of graph.nodes) {
    nextNodes.push(n.id === nodeId ? { ...n, config: { ...n.config, [key]: value } } : n);
  }
  return { ...graph, nodes: nextNodes };
}

export function appendDynamicBranchInGraph(graph: WorkflowGraph, nodeId: string): WorkflowGraph | null {
  const node = graph.nodes.find((n) => n.id === nodeId);
  if (node === undefined) return null;
  if (node.kind === 'agent') {
    const raw: readonly unknown[] = Array.isArray(node.config['outputs']) ? node.config['outputs'] : [];
    const idx = raw.length + 1;
    const nextOut = [
      ...raw,
      { port: `branch_${String(idx)}`, label: `Branch ${String(idx)}`, schema: { type: 'object' } },
    ];
    return patchNodeConfigInGraph(graph, nodeId, 'outputs', nextOut);
  }
  if (node.kind === 'logic.router') {
    const raw: readonly unknown[] = Array.isArray(node.config['branches']) ? node.config['branches'] : [];
    const idx = raw.length + 1;
    const nextBranches = [...raw, { port: `rule_${String(idx)}`, expr: 'true' }];
    return patchNodeConfigInGraph(graph, nodeId, 'branches', nextBranches);
  }
  return null;
}

export function applyColorToSelection(
  graph: WorkflowGraph,
  selectedNodes: ReadonlySet<string>,
  selectedGroups: ReadonlySet<string>,
  color: string | null,
): WorkflowGraph {
  return {
    ...graph,
    nodes: graph.nodes.map((n) => (selectedNodes.has(n.id) ? { ...n, color } : n)),
    groups: graph.groups.map((g) => (selectedGroups.has(g.id) ? { ...g, color } : g)),
  };
}

export function togglePinOnSelection(
  graph: WorkflowGraph,
  selectedNodes: ReadonlySet<string>,
  selectedGroups: ReadonlySet<string>,
): WorkflowGraph {
  return {
    ...graph,
    nodes: graph.nodes.map((n) => (selectedNodes.has(n.id) ? { ...n, pinned: !n.pinned } : n)),
    groups: graph.groups.map((g) => (selectedGroups.has(g.id) ? { ...g, pinned: !g.pinned } : g)),
  };
}

export function resizeEntityInGraph(
  graph: WorkflowGraph,
  kind: 'node' | 'group',
  id: string,
  origW: number,
  origH: number,
  dx: number,
  dy: number,
): WorkflowGraph {
  if (kind === 'node') {
    const nextW = Math.max(210, Math.round(origW + dx));
    return {
      ...graph,
      nodes: graph.nodes.map((n) => (n.id === id ? { ...n, ui: { ...n.ui, width: nextW } } : n)),
    };
  }
  const nextW = Math.max(220, Math.round(origW + dx));
  const nextH = Math.max(140, Math.round(origH + dy));
  return {
    ...graph,
    groups: graph.groups.map((g) => (g.id === id ? { ...g, width: nextW, height: nextH } : g)),
  };
}

export function collectNodeOrigins(
  graph: WorkflowGraph,
  selectedIds: ReadonlySet<string>,
): ReadonlyMap<string, CanvasPoint> {
  const origins = new Map<string, CanvasPoint>();
  for (const n of graph.nodes) {
    if (selectedIds.has(n.id) && !n.pinned) origins.set(n.id, { x: n.ui.x, y: n.ui.y });
  }
  return origins;
}

export function collectGroupDragOrigins(
  graph: WorkflowGraph,
  groupId: string,
): {
  readonly nodeOrigins: ReadonlyMap<string, CanvasPoint>;
  readonly groupOrigins: ReadonlyMap<string, CanvasPoint>;
} | null {
  const group = graph.groups.find((g) => g.id === groupId);
  if (group === undefined || group.pinned) return null;
  const groupOrigins = new Map<string, CanvasPoint>([[groupId, { x: group.x, y: group.y }]]);
  const nodeOrigins = new Map<string, CanvasPoint>();
  for (const nid of nodesInsideGroup(group, graph.nodes)) {
    const n = graph.nodes.find((x) => x.id === nid);
    if (n !== undefined && !n.pinned) nodeOrigins.set(nid, { x: n.ui.x, y: n.ui.y });
  }
  return { nodeOrigins, groupOrigins };
}

export function translateOriginsInGraph(
  graph: WorkflowGraph,
  nodeOrigins: ReadonlyMap<string, CanvasPoint>,
  groupOrigins: ReadonlyMap<string, CanvasPoint>,
  dx: number,
  dy: number,
  snapToGrid: boolean,
): WorkflowGraph {
  return {
    ...graph,
    nodes: graph.nodes.map((n) => {
      const orig = nodeOrigins.get(n.id);
      if (orig === undefined) return n;
      const pos = snapPoint({ x: orig.x + dx, y: orig.y + dy }, snapToGrid);
      return { ...n, ui: { ...n.ui, x: pos.x, y: pos.y } };
    }),
    groups: graph.groups.map((g) => {
      const orig = groupOrigins.get(g.id);
      if (orig === undefined) return g;
      const pos = snapPoint({ x: orig.x + dx, y: orig.y + dy }, snapToGrid);
      return { ...g, x: pos.x, y: pos.y };
    }),
  };
}

export function collectMarqueeNodeIds(
  graph: WorkflowGraph,
  rect: CanvasRect,
  catalog: WorkflowCatalogSnapshot | null,
): ReadonlySet<string> {
  const hit = new Set<string>();
  for (const n of graph.nodes) {
    const bounds = nodeBounds(n, resolveNodeInputs(n, catalog).length, resolveNodeOutputs(n, catalog).length);
    if (rectsIntersect(rect, bounds)) hit.add(n.id);
  }
  return hit;
}
