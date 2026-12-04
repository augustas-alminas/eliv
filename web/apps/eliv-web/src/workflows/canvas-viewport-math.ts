/* oxlint-disable prefer-readonly-parameter-types -- pure viewport & magnetic wire geometry helpers */
import {
  canConnectTypes,
  clampCanvasZoom,
  connectGraphPorts,
  DEFAULT_NODE_WIDTH,
  INITIAL_VIEWPORT,
  matchesPortTypeStrictly,
  resolveNodeInputs,
  resolveNodeOutputs,
  socketWorldPosition,
  type CanvasPoint,
  type CanvasViewport,
  type GraphNode,
  type WorkflowCatalogSnapshot,
  type WorkflowGraph,
} from '$core';

export interface WireSnapTarget {
  readonly side: 'input' | 'output';
  readonly nodeId: string;
  readonly portId: string;
  readonly worldPos: CanvasPoint;
}

export interface WireDragState {
  readonly side: 'from_output' | 'from_input';
  readonly nodeId: string;
  readonly portId: string;
  readonly typeId: string;
  readonly startWorld: CanvasPoint;
  readonly cursorWorld: CanvasPoint;
  readonly snapTarget: WireSnapTarget | null;
}

export interface HoveredSocketTip {
  readonly side: 'input' | 'output';
  readonly label: string;
  readonly typeId: string;
  readonly screenX: number;
  readonly screenY: number;
}

export interface MeasuredNodeSize {
  readonly width: number;
  readonly height: number;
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

export function finalizeWireDrag(
  pending: WireDragState,
  zoom: number,
  graph: WorkflowGraph,
  catalog: WorkflowCatalogSnapshot | null,
): { readonly graph?: WorkflowGraph; readonly error?: string; readonly openPicker?: WireDragState } {
  if (pending.snapTarget !== null) {
    const res = resolveWireDropConnection(
      pending,
      pending.snapTarget.side,
      pending.snapTarget.nodeId,
      pending.snapTarget.portId,
      graph,
      catalog,
    );
    return res.error === null ? { graph: res.graph } : { error: res.error };
  }
  const dragPx =
    Math.hypot(pending.cursorWorld.x - pending.startWorld.x, pending.cursorWorld.y - pending.startWorld.y) * zoom;
  return dragPx >= 18 ? { openPicker: pending } : {};
}

export function findMagneticSocketTarget(
  drag: WireDragState,
  cursorWorld: CanvasPoint,
  maxWorldDist: number,
  graph: WorkflowGraph,
  socketOffsets: ReadonlyMap<string, CanvasPoint>,
  catalog: WorkflowCatalogSnapshot | null,
): WireSnapTarget | null {
  let best: WireSnapTarget | null = null;
  let bestDist = maxWorldDist;
  const wantSide: 'input' | 'output' = drag.side === 'from_output' ? 'input' : 'output';
  const keySide = wantSide === 'input' ? 'in' : 'out';

  for (const node of graph.nodes) {
    if (node.id === drag.nodeId) continue;
    const ports =
      wantSide === 'input'
        ? resolveNodeInputs(node, catalog).filter((p) => p.mode !== 'policy_static')
        : resolveNodeOutputs(node, catalog);
    for (let i = 0; i < ports.length; i += 1) {
      const p = ports[i];
      if (p === undefined) continue;
      const ok =
        wantSide === 'input'
          ? 'mode' in p && p.mode === 'widget_or_wire'
            ? matchesPortTypeStrictly(drag.typeId, p.type_id, catalog)
            : canConnectTypes(drag.typeId, p.type_id, catalog)
          : canConnectTypes(p.type_id, drag.typeId, catalog);
      if (!ok) continue;
      const off = node.collapsed ? undefined : socketOffsets.get(`${node.id}:${keySide}:${p.id}`);
      const pos =
        off === undefined
          ? socketWorldPosition(node, wantSide, i, node.ui.width ?? DEFAULT_NODE_WIDTH)
          : { x: node.ui.x + off.x, y: node.ui.y + off.y };
      const dist = Math.hypot(pos.x - cursorWorld.x, pos.y - cursorWorld.y);
      if (dist < bestDist) {
        bestDist = dist;
        best = { side: wantSide, nodeId: node.id, portId: p.id, worldPos: pos };
      }
    }
  }
  return best;
}

export function fitMeasuredGraphToViewport(
  graph: WorkflowGraph,
  nodeSizes: ReadonlyMap<string, MeasuredNodeSize>,
  stageWidth: number,
  stageHeight: number,
  padding = 72,
): CanvasViewport {
  if (graph.nodes.length === 0 && graph.groups.length === 0) return INITIAL_VIEWPORT;
  let minX = Number.POSITIVE_INFINITY;
  let minY = Number.POSITIVE_INFINITY;
  let maxX = Number.NEGATIVE_INFINITY;
  let maxY = Number.NEGATIVE_INFINITY;
  for (const n of graph.nodes) {
    const measured = nodeSizes.get(n.id);
    const w = measured?.width ?? n.ui.width ?? DEFAULT_NODE_WIDTH;
    const h = measured?.height ?? (n.collapsed ? 34 : 190);
    minX = Math.min(minX, n.ui.x);
    minY = Math.min(minY, n.ui.y);
    maxX = Math.max(maxX, n.ui.x + w);
    maxY = Math.max(maxY, n.ui.y + h);
  }
  for (const g of graph.groups) {
    minX = Math.min(minX, g.x);
    minY = Math.min(minY, g.y);
    maxX = Math.max(maxX, g.x + g.width);
    maxY = Math.max(maxY, g.y + g.height);
  }
  const spanW = Math.max(120, maxX - minX);
  const spanH = Math.max(120, maxY - minY);
  const availW = Math.max(200, stageWidth - padding * 2);
  const availH = Math.max(180, stageHeight - padding * 2);
  const zoom = clampCanvasZoom(Math.min(1.05, availW / spanW, availH / spanH));
  return {
    zoom,
    panX: (stageWidth - spanW * zoom) / 2 - minX * zoom,
    panY: (stageHeight - spanH * zoom) / 2 - minY * zoom,
  };
}

function isPointCrowded(nodes: readonly GraphNode[], x: number, y: number): boolean {
  for (const n of nodes) {
    if (Math.hypot(n.ui.x - x, n.ui.y - y) < 32) return true;
  }
  return false;
}

export function computeSpawnPoint(
  viewport: CanvasViewport,
  stageWidth: number,
  stageHeight: number,
  graph: WorkflowGraph,
): CanvasPoint {
  let x = (stageWidth / 2 - viewport.panX) / viewport.zoom - DEFAULT_NODE_WIDTH / 2;
  let y = (stageHeight / 2 - viewport.panY) / viewport.zoom - 60;
  for (let attempt = 0; attempt < 10; attempt += 1) {
    if (!isPointCrowded(graph.nodes, x, y)) break;
    x += 28;
    y += 28;
  }
  return { x, y };
}

export function computeWheelViewport(
  event: WheelEvent,
  hostRect: DOMRect,
  viewport: CanvasViewport,
  zoomAt: (vp: CanvasViewport, anchor: CanvasPoint, factor: number) => CanvasViewport,
): CanvasViewport {
  const unit = event.deltaMode === 1 ? 18 : event.deltaMode === 2 ? hostRect.height * 0.75 : 1;
  const dy = Math.max(-180, Math.min(180, event.deltaY * unit));
  const dx = Math.max(-180, Math.min(180, event.deltaX * unit));
  if (event.shiftKey && !event.ctrlKey) {
    return { ...viewport, panX: viewport.panX - (dx === 0 ? dy : dx) };
  }
  const anchor = { x: event.clientX - hostRect.left, y: event.clientY - hostRect.top };
  const factor = Math.exp(-dy * (event.ctrlKey ? 0.004 : 0.0014));
  return zoomAt(viewport, anchor, factor);
}
