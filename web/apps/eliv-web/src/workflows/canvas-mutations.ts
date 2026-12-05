/* oxlint-disable prefer-readonly-parameter-types -- workflow graph mutation helpers */
import type { GraphPoint, GraphTone, GraphWireDraft } from 'veil-graph';
import {
  connectGraphPorts,
  createNodeFromDescriptor,
  DEFAULT_NODE_WIDTH,
  findCompatiblePortId,
  graphToneToColor,
  snapPoint,
  type GraphNode,
  type NodeDescriptor,
  type WorkflowCatalogSnapshot,
  type WorkflowGraph,
} from '$core';

export function buildAddedNodeGraph(
  graph: WorkflowGraph,
  desc: NodeDescriptor,
  worldPos: GraphPoint,
  snapToGrid: boolean,
  pendingWire: GraphWireDraft | null,
  catalog: WorkflowCatalogSnapshot | null,
): { readonly graph: WorkflowGraph; readonly node: GraphNode } {
  const offsetX =
    pendingWire === null
      ? worldPos.x - DEFAULT_NODE_WIDTH / 2
      : pendingWire.side === 'from_input'
        ? worldPos.x - DEFAULT_NODE_WIDTH
        : worldPos.x;
  const offsetY = pendingWire === null ? worldPos.y - 16 : worldPos.y - 24;
  const pos = snapPoint({ x: offsetX, y: offsetY }, snapToGrid);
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
  return {
    ...graph,
    nodes: graph.nodes.map((n) => (n.id === nodeId ? { ...n, config: { ...n.config, [key]: value } } : n)),
  };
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

export function applyToneToSelection(
  graph: WorkflowGraph,
  selectedNodes: ReadonlySet<string>,
  selectedGroups: ReadonlySet<string>,
  tone: GraphTone,
): WorkflowGraph {
  const color = graphToneToColor(tone);
  return {
    ...graph,
    nodes: graph.nodes.map((n) => (selectedNodes.has(n.id) ? { ...n, color } : n)),
    groups: graph.groups.map((g) => (selectedGroups.has(g.id) ? { ...g, tone: color, color } : g)),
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

export function applyMovedPositions(
  graph: WorkflowGraph,
  nodePositions: ReadonlyMap<string, GraphPoint>,
  groupPositions: ReadonlyMap<string, GraphPoint>,
): WorkflowGraph {
  return {
    ...graph,
    nodes: graph.nodes.map((n) => {
      const p = nodePositions.get(n.id);
      return p === undefined ? n : { ...n, ui: { ...n.ui, x: p.x, y: p.y } };
    }),
    groups: graph.groups.map((g) => {
      const p = groupPositions.get(g.id);
      return p === undefined ? g : { ...g, x: p.x, y: p.y };
    }),
  };
}

export function applyResizedEntity(
  graph: WorkflowGraph,
  kind: 'node' | 'group',
  id: string,
  width: number,
  height: number,
): WorkflowGraph {
  if (kind === 'node') {
    return {
      ...graph,
      nodes: graph.nodes.map((n) => (n.id === id ? { ...n, ui: { ...n.ui, width } } : n)),
    };
  }
  return {
    ...graph,
    groups: graph.groups.map((g) => (g.id === id ? { ...g, width, height } : g)),
  };
}
