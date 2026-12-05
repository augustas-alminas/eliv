/* oxlint-disable prefer-readonly-parameter-types -- ReadonlyMap inputs are never mutated */
import type {
  GraphConnectionEndpoint,
  GraphDocument,
  GraphEdgeKind,
  GraphEdgeModel,
  GraphGroupModel,
  GraphNodeModel,
  GraphPortDef,
  GraphPortShape,
  GraphStepStatus,
  GraphTone,
} from 'veil-graph';
import {
  canConnectTypes,
  findNodeDescriptor,
  findTypeDescriptor,
  isBranchFlowPort,
  normalizeNodeColorKey,
  portSemanticTone,
  resolveNodeInputs,
  resolveNodeOutputs,
} from './workflow-canvas-ports';
import { areaLabelOf, formatPortDisplayLabel, formatPortTypeLabel } from './workflow-catalog-display';
import type {
  EdgeKind,
  GraphEdge,
  GraphNode,
  NodeGroup,
  WorkflowCatalogSnapshot,
  WorkflowGraph,
  WorkflowRunStepRecord,
} from './workflow-types';

function isGraphTone(value: string): value is GraphTone {
  return (
    value === 'neutral' ||
    value === 'accent' ||
    value === 'ok' ||
    value === 'warn' ||
    value === 'fail' ||
    value === 'info'
  );
}

/** Maps legacy palette keys or Veil tone names onto Veil's 6 OKLCH GraphTone scales. */
export function colorToGraphTone(color: string | null | undefined): GraphTone {
  if (color === null || color === undefined || color === '') return 'neutral';
  if (isGraphTone(color)) return color;
  const key = normalizeNodeColorKey(color);
  if (key === 'sage') return 'ok';
  if (key === 'rose') return 'fail';
  if (key === 'ochre' || key === 'terra') return 'warn';
  if (key === 'ice' || key === 'teal') return 'info';
  if (key === 'indigo' || key === 'plum') return 'accent';
  return 'neutral';
}

/** Converts a Veil GraphTone back to a persisted workflow node/group color token. */
export function graphToneToColor(tone: GraphTone): string | null {
  return tone === 'neutral' ? null : tone;
}

function portTone(portId: string, typeId: string): GraphTone {
  const sem = portSemanticTone(portId, typeId);
  if (sem !== null) return sem;
  if (typeId === 'flow') return 'neutral';
  if (typeId === 'tool' || typeId === 'skill') return 'accent';
  if (typeId === 'files' || typeId === 'bool') return 'warn';
  if (typeId === 'number') return 'ok';
  return 'info';
}

function portShape(typeId: string, catalog: WorkflowCatalogSnapshot | null): GraphPortShape {
  if (typeId === 'flow') return 'flow';
  if (typeId === 'tool' || typeId === 'skill') return 'diamond';
  const td = findTypeDescriptor(catalog, typeId);
  const hint = td?.shape_hint ?? td?.socket_shape;
  if (hint === 'square' || hint === 'diamond' || hint === 'circle') return hint;
  return 'circle';
}

function stepStatusOf(step: WorkflowRunStepRecord | undefined): GraphStepStatus {
  if (step === undefined) return 'idle';
  if (step.status === 'running') return 'running';
  if (step.status === 'succeeded') return 'ok';
  if (step.status === 'waiting_approval') return 'warn';
  if (step.status === 'failed') return 'fail';
  if (step.status === 'skipped' || step.status === 'cancelled') return 'skipped';
  return 'idle';
}

function edgeKindOf(kind: EdgeKind): GraphEdgeKind {
  if (kind === 'flow') return 'flow';
  if (kind === 'tool') return 'dashed';
  if (kind === 'skill') return 'dotted';
  return 'data';
}

function toVeilInputPorts(
  node: GraphNode,
  edges: readonly GraphEdge[],
  catalog: WorkflowCatalogSnapshot | null,
): readonly GraphPortDef[] {
  const wiredInputPorts = new Set(edges.filter((e) => e.to === node.id).map((e) => e.to_port));
  return resolveNodeInputs(node, catalog)
    .filter((inp) => inp.mode === 'wire_only' || wiredInputPorts.has(inp.id))
    .map((inp) => ({
      id: inp.id,
      label: formatPortDisplayLabel(inp, 'input'),
      side: 'input',
      kind: inp.type_id === 'flow' ? 'flow' : 'data',
      typeId: inp.type_id,
      typeLabel: formatPortTypeLabel(inp.type_id),
      tone: portTone(inp.id, inp.type_id),
      shape: portShape(inp.type_id, catalog),
      multi: inp.multi,
    }));
}

function toVeilOutputPorts(node: GraphNode, catalog: WorkflowCatalogSnapshot | null): readonly GraphPortDef[] {
  return resolveNodeOutputs(node, catalog).map((out) => ({
    id: out.id,
    label: formatPortDisplayLabel(out, 'output'),
    side: 'output',
    kind: out.type_id === 'flow' ? 'flow' : 'data',
    typeId: out.type_id,
    typeLabel: formatPortTypeLabel(out.type_id),
    tone: portTone(out.id, out.type_id),
    shape: portShape(out.type_id, catalog),
    pill: isBranchFlowPort(node.kind, out.type_id),
  }));
}

function toVeilNode(
  node: GraphNode,
  edges: readonly GraphEdge[],
  catalog: WorkflowCatalogSnapshot | null,
  step: WorkflowRunStepRecord | undefined,
): GraphNodeModel {
  const desc = findNodeDescriptor(catalog, node.kind);
  return {
    id: node.id,
    title: node.label,
    badge: desc === undefined ? node.kind : areaLabelOf(desc),
    x: node.ui.x,
    y: node.ui.y,
    width: node.ui.width ?? undefined,
    height: node.ui.height ?? undefined,
    tone: colorToGraphTone(node.color),
    state: node.state,
    status: stepStatusOf(step),
    collapsed: node.collapsed,
    pinned: node.pinned,
    inputs: toVeilInputPorts(node, edges, catalog),
    outputs: toVeilOutputPorts(node, catalog),
  };
}

function toVeilGroup(group: NodeGroup): GraphGroupModel {
  return {
    id: group.id,
    title: group.title,
    x: group.x,
    y: group.y,
    width: group.width,
    height: group.height,
    tone: colorToGraphTone(group.tone ?? group.color),
    state: group.bypassed === true ? 'bypass' : group.state,
  };
}

function toVeilEdge(
  edge: GraphEdge,
  nodeMap: ReadonlyMap<string, GraphNodeModel>,
  stepByNodeId: ReadonlyMap<string, WorkflowRunStepRecord>,
): GraphEdgeModel {
  const srcNode = nodeMap.get(edge.from);
  const srcPort = srcNode?.outputs.find((p) => p.id === edge.from_port);
  const srcStep = stepByNodeId.get(edge.from);
  const dstStep = stepByNodeId.get(edge.to);
  const isTrace = stepByNodeId.size > 0;
  const active =
    isTrace &&
    srcStep !== undefined &&
    (edge.kind === 'flow'
      ? srcStep.selected_ports.includes(edge.from_port)
      : srcStep.status === 'succeeded' && dstStep !== undefined && dstStep.status !== 'skipped');
  const pulsing =
    isTrace &&
    ((dstStep?.status === 'running' &&
      srcStep !== undefined &&
      (edge.kind === 'flow' ? srcStep.selected_ports.includes(edge.from_port) : srcStep.status === 'succeeded')) ||
      (edge.kind === 'flow' && srcStep?.status === 'running' && dstStep === undefined));
  const dimmed =
    isTrace &&
    !active &&
    !pulsing &&
    (dstStep?.status === 'skipped' ||
      (edge.kind === 'flow' && srcStep !== undefined && !srcStep.selected_ports.includes(edge.from_port)));

  return {
    id: edge.id,
    from: edge.from,
    fromPort: edge.from_port,
    to: edge.to,
    toPort: edge.to_port,
    kind: edgeKindOf(edge.kind),
    tone: srcPort?.tone ?? (edge.kind === 'flow' ? 'neutral' : 'info'),
    active,
    pulsing,
    dimmed,
  };
}

/** Projects a `WorkflowGraph` (+ optional live run trace steps) onto `veil-graph`'s `GraphDocument`. */
export function workflowGraphToVeilGraph(
  graph: WorkflowGraph,
  catalog: WorkflowCatalogSnapshot | null,
  stepByNodeId: ReadonlyMap<string, WorkflowRunStepRecord> = new Map(),
): GraphDocument {
  const nodes = graph.nodes.map((n) => toVeilNode(n, graph.edges, catalog, stepByNodeId.get(n.id)));
  const nodeMap = new Map(nodes.map((n) => [n.id, n]));
  const edges = graph.edges.map((e) => toVeilEdge(e, nodeMap, stepByNodeId));
  const groups = graph.groups.map(toVeilGroup);
  return { nodes, edges, groups };
}

/** Connection compatibility predicate bridging `veil-graph` sockets to ELIV's `TypeRegistry`. */
export function canConnectWorkflowPorts(
  from: GraphConnectionEndpoint,
  to: GraphConnectionEndpoint,
  catalog: WorkflowCatalogSnapshot | null,
): boolean {
  if (from.nodeId === to.nodeId) return false;
  if (from.kind !== to.kind) return false;
  return canConnectTypes(from.typeId, to.typeId, catalog);
}
