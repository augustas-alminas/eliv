/* oxlint-disable prefer-readonly-parameter-types -- ReadonlyMap and ReadonlySet parameters are read-only */
import {
  cubicBezierMidpoint,
  cubicBezierMidpointAngle,
  cubicBezierPath,
  estimatedNodeRect,
  fallbackSocketPosition,
  groupContainsNode,
  rectsIntersect,
  snapPoint,
} from './geometry';
import {
  defaultCanConnect,
  toneDotVar,
  type GraphCanConnect,
  type GraphDocument,
  type GraphEdgeModel,
  type GraphNodeModel,
  type GraphPoint,
  type GraphRect,
  type GraphSize,
  type GraphWireDraft,
  type GraphWireSnap,
} from './types';

export interface RenderedEdge {
  readonly edge: GraphEdgeModel;
  readonly path: string;
  readonly mid: GraphPoint;
  readonly angle: number;
  readonly color: string;
  readonly connSelected: boolean;
  readonly selected: boolean;
  readonly hovered: boolean;
}

export function resolveSocketWorld(
  node: GraphNodeModel,
  side: 'input' | 'output',
  portId: string,
  offsets: ReadonlyMap<string, GraphPoint>,
  sizes: ReadonlyMap<string, GraphSize>,
): GraphPoint {
  if (node.collapsed !== true) {
    const keySide = side === 'input' ? 'in' : 'out';
    const offset = offsets.get(`${node.id}:${keySide}:${portId}`);
    if (offset !== undefined) return { x: node.x + offset.x, y: node.y + offset.y };
  }
  const ports = side === 'output' ? node.outputs : node.inputs;
  const idx = Math.max(
    0,
    ports.findIndex((p) => p.id === portId),
  );
  return fallbackSocketPosition(node, side, idx, sizes.get(node.id));
}

export function findMagneticSnap(
  draft: GraphWireDraft,
  cursorWorld: GraphPoint,
  maxWorldDist: number,
  doc: GraphDocument,
  offsets: ReadonlyMap<string, GraphPoint>,
  sizes: ReadonlyMap<string, GraphSize>,
  canConnect: GraphCanConnect = defaultCanConnect,
): GraphWireSnap | null {
  let best: GraphWireSnap | null = null;
  let bestDist = maxWorldDist;
  const wantSide: 'input' | 'output' = draft.side === 'from_output' ? 'input' : 'output';
  const dragEndpoint = { nodeId: draft.nodeId, portId: draft.portId, kind: draft.kind, typeId: draft.typeId };

  for (const node of doc.nodes) {
    if (node.id === draft.nodeId) continue;
    const ports = wantSide === 'input' ? node.inputs : node.outputs;
    for (const port of ports) {
      const target = { nodeId: node.id, portId: port.id, kind: port.kind, typeId: port.typeId };
      const ok = wantSide === 'input' ? canConnect(dragEndpoint, target) : canConnect(target, dragEndpoint);
      if (!ok) continue;
      const pos = resolveSocketWorld(node, wantSide, port.id, offsets, sizes);
      const dist = Math.hypot(pos.x - cursorWorld.x, pos.y - cursorWorld.y);
      if (dist < bestDist) {
        bestDist = dist;
        best = { side: wantSide, nodeId: node.id, portId: port.id, worldPos: pos };
      }
    }
  }
  return best;
}

export function buildRenderedEdges(
  doc: GraphDocument,
  offsets: ReadonlyMap<string, GraphPoint>,
  sizes: ReadonlyMap<string, GraphSize>,
  selectedNodes: ReadonlySet<string>,
  selectedEdges: ReadonlySet<string>,
  hoveredEdgeId: string | null,
): readonly RenderedEdge[] {
  const byId = new Map(doc.nodes.map((node) => [node.id, node]));
  const out: RenderedEdge[] = [];
  for (const edge of doc.edges) {
    const src = byId.get(edge.from);
    const dst = byId.get(edge.to);
    if (src === undefined || dst === undefined) continue;
    const fromPt = resolveSocketWorld(src, 'output', edge.fromPort, offsets, sizes);
    const toPt = resolveSocketWorld(dst, 'input', edge.toPort, offsets, sizes);
    const srcPort = src.outputs.find((p) => p.id === edge.fromPort);
    const tone = edge.tone ?? srcPort?.tone ?? (edge.kind === 'flow' ? 'neutral' : 'info');
    out.push({
      edge,
      path: cubicBezierPath(fromPt, toPt),
      mid: cubicBezierMidpoint(fromPt, toPt),
      angle: cubicBezierMidpointAngle(fromPt, toPt),
      color: toneDotVar(tone),
      connSelected: selectedNodes.has(edge.from) || selectedNodes.has(edge.to),
      selected: selectedEdges.has(edge.id),
      hovered: hoveredEdgeId === edge.id,
    });
  }
  return out.toSorted((a, b) => Number(a.connSelected || a.selected) - Number(b.connSelected || b.selected));
}

export function collectNodesInMarquee(
  doc: GraphDocument,
  marquee: GraphRect,
  sizes: ReadonlyMap<string, GraphSize>,
): ReadonlySet<string> {
  const hit = new Set<string>();
  for (const node of doc.nodes) {
    if (rectsIntersect(marquee, estimatedNodeRect(node, sizes.get(node.id)))) hit.add(node.id);
  }
  return hit;
}

export function collectGroupDragTargets(
  doc: GraphDocument,
  groupId: string,
): { readonly nodeOrigins: Map<string, GraphPoint>; readonly groupOrigins: Map<string, GraphPoint> } | null {
  const group = doc.groups.find((g) => g.id === groupId);
  if (group === undefined) return null;
  const groupOrigins = new Map<string, GraphPoint>([[group.id, { x: group.x, y: group.y }]]);
  const nodeOrigins = new Map<string, GraphPoint>();
  for (const node of doc.nodes) {
    if (node.pinned !== true && groupContainsNode(group, node)) {
      nodeOrigins.set(node.id, { x: node.x, y: node.y });
    }
  }
  return { nodeOrigins, groupOrigins };
}

export function translateOrigins(
  origins: ReadonlyMap<string, GraphPoint>,
  dx: number,
  dy: number,
  snap: boolean,
): ReadonlyMap<string, GraphPoint> {
  const next = new Map<string, GraphPoint>();
  for (const [id, pt] of origins) {
    next.set(id, snapPoint({ x: pt.x + dx, y: pt.y + dy }, snap));
  }
  return next;
}
