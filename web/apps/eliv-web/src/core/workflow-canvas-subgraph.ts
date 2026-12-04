/* oxlint-disable prefer-readonly-parameter-types -- ReadonlySet inputs are never mutated */
import { groupContainsNode } from './workflow-canvas-geometry';
import { makeUniqueId } from './workflow-canvas-history';
import { resolveNodeInputs, resolveNodeOutputs } from './workflow-canvas-ports';
import type {
  GraphEdge,
  GraphNode,
  SubgraphBody,
  SubgraphPort,
  WorkflowCatalogSnapshot,
  WorkflowGraph,
} from './workflow-types';

interface SubgraphPartition {
  readonly boundaryInputs: SubgraphPort[];
  readonly boundaryOutputs: SubgraphPort[];
  readonly innerEdges: GraphEdge[];
  readonly outerEdges: GraphEdge[];
}

function partitionSubgraphEdges(
  graph: WorkflowGraph,
  nodeIds: ReadonlySet<string>,
  innerNodes: readonly GraphNode[],
  subId: string,
  catalog: WorkflowCatalogSnapshot | null,
): SubgraphPartition {
  const boundaryInputs: SubgraphPort[] = [];
  const boundaryOutputs: SubgraphPort[] = [];
  const innerEdges: GraphEdge[] = [];
  const outerEdges: GraphEdge[] = [];
  const takenInner = new Set<string>();

  for (const e of graph.edges) {
    const fromIn = nodeIds.has(e.from);
    const toIn = nodeIds.has(e.to);
    if (fromIn && toIn) {
      innerEdges.push(e);
      takenInner.add(e.id);
    } else if (!fromIn && toIn) {
      const dst = innerNodes.find((n) => n.id === e.to);
      const dstPort = dst === undefined ? undefined : resolveNodeInputs(dst, catalog).find((p) => p.id === e.to_port);
      const portId = `in_${e.to}_${e.to_port}`;
      if (!boundaryInputs.some((p) => p.id === portId)) {
        boundaryInputs.push({ id: portId, label: dstPort?.label ?? e.to_port, type_id: dstPort?.type_id ?? 'json' });
      }
      outerEdges.push({ ...e, to: subId, to_port: portId });
      const ie = makeUniqueId('ie', takenInner);
      takenInner.add(ie);
      innerEdges.push({ id: ie, kind: e.kind, from: '__in__', from_port: portId, to: e.to, to_port: e.to_port });
    } else if (fromIn && !toIn) {
      const src = innerNodes.find((n) => n.id === e.from);
      const srcPort =
        src === undefined ? undefined : resolveNodeOutputs(src, catalog).find((p) => p.id === e.from_port);
      const portId = `out_${e.from}_${e.from_port}`;
      if (!boundaryOutputs.some((p) => p.id === portId)) {
        boundaryOutputs.push({ id: portId, label: srcPort?.label ?? e.from_port, type_id: srcPort?.type_id ?? 'json' });
      }
      outerEdges.push({ ...e, from: subId, from_port: portId });
      const ie = makeUniqueId('ie', takenInner);
      takenInner.add(ie);
      innerEdges.push({ id: ie, kind: e.kind, from: e.from, from_port: e.from_port, to: '__out__', to_port: portId });
    } else {
      outerEdges.push(e);
    }
  }
  return { boundaryInputs, boundaryOutputs, innerEdges, outerEdges };
}

function makeBoundaryNode(
  id: string,
  kind: 'subgraph.input' | 'subgraph.output',
  label: string,
  x: number,
  y: number,
): GraphNode {
  return {
    id,
    kind,
    label,
    config: {},
    state: 'normal',
    pinned: false,
    collapsed: false,
    color: null,
    subgraph: null,
    ui: { x, y },
  };
}

/** Packs selected nodes into one inline `workflow.subgraph` node with auto-exposed typed boundary ports. */
export function packSelectionToSubgraph(
  graph: WorkflowGraph,
  nodeIds: ReadonlySet<string>,
  catalog: WorkflowCatalogSnapshot | null,
  label = 'Subgraph',
): { readonly graph: WorkflowGraph; readonly subgraphNodeId: string | null } {
  const innerNodes = graph.nodes.filter((n) => nodeIds.has(n.id));
  if (innerNodes.length < 2) return { graph, subgraphNodeId: null };

  const subId = makeUniqueId('sub', new Set(graph.nodes.map((n) => n.id)));
  const avgX = Math.round(innerNodes.reduce((s, n) => s + n.ui.x, 0) / innerNodes.length);
  const avgY = Math.round(innerNodes.reduce((s, n) => s + n.ui.y, 0) / innerNodes.length);
  const part = partitionSubgraphEdges(graph, nodeIds, innerNodes, subId, catalog);

  const subgraph: SubgraphBody = {
    inputs: part.boundaryInputs,
    outputs: part.boundaryOutputs,
    groups: graph.groups.filter((g) => innerNodes.every((n) => groupContainsNode(g, n))),
    nodes: [
      makeBoundaryNode('__in__', 'subgraph.input', 'Subgraph Inputs', avgX - 320, avgY),
      ...innerNodes,
      makeBoundaryNode('__out__', 'subgraph.output', 'Subgraph Outputs', avgX + 360, avgY),
    ],
    edges: part.innerEdges,
  };
  const subNode: GraphNode = {
    id: subId,
    kind: 'workflow.subgraph',
    label,
    config: {},
    state: 'normal',
    pinned: false,
    collapsed: false,
    color: null,
    ui: { x: avgX, y: avgY },
    subgraph,
  };

  return {
    graph: { ...graph, nodes: [...graph.nodes.filter((n) => !nodeIds.has(n.id)), subNode], edges: part.outerEdges },
    subgraphNodeId: subId,
  };
}

function rewireUnpackedEdges(
  graph: WorkflowGraph,
  subNodeId: string,
  body: SubgraphBody,
  inIds: ReadonlySet<string>,
  outIds: ReadonlySet<string>,
): readonly GraphEdge[] {
  const taken = new Set(graph.edges.map((e) => e.id));
  const out: GraphEdge[] = [];
  for (const e of graph.edges) {
    if (e.to === subNodeId) {
      for (const target of body.edges.filter((ie) => inIds.has(ie.from) && ie.from_port === e.to_port)) {
        const id = makeUniqueId('e', taken);
        taken.add(id);
        out.push({ id, kind: e.kind, from: e.from, from_port: e.from_port, to: target.to, to_port: target.to_port });
      }
    } else if (e.from === subNodeId) {
      for (const src of body.edges.filter((ie) => outIds.has(ie.to) && ie.to_port === e.from_port)) {
        const id = makeUniqueId('e', taken);
        taken.add(id);
        out.push({ id, kind: e.kind, from: src.from, from_port: src.from_port, to: e.to, to_port: e.to_port });
      }
    } else {
      out.push(e);
    }
  }
  for (const ie of body.edges) {
    if (!inIds.has(ie.from) && !outIds.has(ie.to)) {
      const id = taken.has(ie.id) ? makeUniqueId('e', taken) : ie.id;
      taken.add(id);
      out.push({ ...ie, id });
    }
  }
  return out;
}

/** Unpacks an inline `workflow.subgraph` node back into the parent graph, rewiring boundary connections. */
export function unpackSubgraphNode(graph: WorkflowGraph, subNodeId: string): WorkflowGraph {
  const subNode = graph.nodes.find((n) => n.id === subNodeId && n.kind === 'workflow.subgraph');
  if (subNode === undefined || subNode.subgraph === undefined || subNode.subgraph === null) return graph;
  const body = subNode.subgraph;
  const realInnerNodes = body.nodes.filter((n) => n.kind !== 'subgraph.input' && n.kind !== 'subgraph.output');
  const inIds = new Set(body.nodes.filter((n) => n.kind === 'subgraph.input').map((n) => n.id));
  const outIds = new Set(body.nodes.filter((n) => n.kind === 'subgraph.output').map((n) => n.id));
  const edges = rewireUnpackedEdges(graph, subNodeId, body, inIds, outIds);
  return {
    ...graph,
    nodes: [...graph.nodes.filter((n) => n.id !== subNodeId), ...realInnerNodes],
    groups: [...graph.groups, ...body.groups],
    edges,
  };
}
