import type { GraphNode, NodeGroup } from './workflow-types';

export interface CanvasViewport {
  readonly panX: number;
  readonly panY: number;
  readonly zoom: number;
}

export interface CanvasPoint {
  readonly x: number;
  readonly y: number;
}

export interface CanvasRect {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

export const MIN_CANVAS_ZOOM = 0.25;
export const MAX_CANVAS_ZOOM = 2.5;
export const DEFAULT_NODE_WIDTH = 256;
export const NODE_HEADER_HEIGHT = 34;
export const NODE_ROW_HEIGHT = 28;
export const NODE_FOOTER_PAD = 12;
export const DEFAULT_GRID_SIZE = 20;

export const INITIAL_VIEWPORT: CanvasViewport = { panX: 48, panY: 48, zoom: 1 };

export function clampCanvasZoom(zoom: number): number {
  if (!Number.isFinite(zoom)) return 1;
  return Math.min(MAX_CANVAS_ZOOM, Math.max(MIN_CANVAS_ZOOM, zoom));
}

export function screenToWorld(point: CanvasPoint, viewport: CanvasViewport): CanvasPoint {
  return {
    x: (point.x - viewport.panX) / viewport.zoom,
    y: (point.y - viewport.panY) / viewport.zoom,
  };
}

export function worldToScreen(point: CanvasPoint, viewport: CanvasViewport): CanvasPoint {
  return {
    x: point.x * viewport.zoom + viewport.panX,
    y: point.y * viewport.zoom + viewport.panY,
  };
}

/** Zooms around a screen-space anchor point so the world point under the cursor stays stationary. */
export function zoomViewportAt(viewport: CanvasViewport, anchorScreen: CanvasPoint, factor: number): CanvasViewport {
  const nextZoom = clampCanvasZoom(viewport.zoom * factor);
  const worldAnchor = screenToWorld(anchorScreen, viewport);
  return {
    zoom: nextZoom,
    panX: anchorScreen.x - worldAnchor.x * nextZoom,
    panY: anchorScreen.y - worldAnchor.y * nextZoom,
  };
}

export function snapValue(value: number, gridSize = DEFAULT_GRID_SIZE): number {
  if (gridSize <= 1) return Math.round(value);
  return Math.round(value / gridSize) * gridSize;
}

export function snapPoint(point: CanvasPoint, enabled: boolean, gridSize = DEFAULT_GRID_SIZE): CanvasPoint {
  if (!enabled) return point;
  return { x: snapValue(point.x, gridSize), y: snapValue(point.y, gridSize) };
}

export function estimateNodeSize(
  node: GraphNode,
  inputCount: number,
  outputCount: number,
): { readonly width: number; readonly height: number } {
  const width = node.ui.width ?? DEFAULT_NODE_WIDTH;
  if (node.collapsed) return { width, height: NODE_HEADER_HEIGHT };
  const rows = Math.max(1, inputCount, outputCount);
  const height = node.ui.height ?? NODE_HEADER_HEIGHT + rows * NODE_ROW_HEIGHT + NODE_FOOTER_PAD;
  return { width, height };
}

export function nodeBounds(node: GraphNode, inputCount: number, outputCount: number): CanvasRect {
  const { width, height } = estimateNodeSize(node, inputCount, outputCount);
  return { x: node.ui.x, y: node.ui.y, width, height };
}

export function normalizeRect(a: CanvasPoint, b: CanvasPoint): CanvasRect {
  return {
    x: Math.min(a.x, b.x),
    y: Math.min(a.y, b.y),
    width: Math.abs(b.x - a.x),
    height: Math.abs(b.y - a.y),
  };
}

export function rectsIntersect(a: CanvasRect, b: CanvasRect): boolean {
  return a.x <= b.x + b.width && a.x + a.width >= b.x && a.y <= b.y + b.height && a.y + a.height >= b.y;
}

/** Dynamic ComfyUI container containment: true if node anchor lies inside container bounds. */
export function groupContainsNode(group: NodeGroup, node: GraphNode): boolean {
  return (
    node.ui.x >= group.x &&
    node.ui.x <= group.x + group.width &&
    node.ui.y >= group.y &&
    node.ui.y <= group.y + group.height
  );
}

export function nodesInsideGroup(group: NodeGroup, nodes: readonly GraphNode[]): readonly string[] {
  return nodes.filter((n) => groupContainsNode(group, n)).map((n) => n.id);
}

/** Fits all nodes & containers comfortably inside a viewport box with padding. */
export function fitGraphToViewport(
  nodes: readonly GraphNode[],
  groups: readonly NodeGroup[],
  stageWidth: number,
  stageHeight: number,
  padding = 56,
): CanvasViewport {
  if (nodes.length === 0 && groups.length === 0) return INITIAL_VIEWPORT;
  let minX = Number.POSITIVE_INFINITY;
  let minY = Number.POSITIVE_INFINITY;
  let maxX = Number.NEGATIVE_INFINITY;
  let maxY = Number.NEGATIVE_INFINITY;

  for (const n of nodes) {
    const size = estimateNodeSize(n, 3, 2);
    minX = Math.min(minX, n.ui.x);
    minY = Math.min(minY, n.ui.y);
    maxX = Math.max(maxX, n.ui.x + size.width);
    maxY = Math.max(maxY, n.ui.y + size.height);
  }
  for (const g of groups) {
    minX = Math.min(minX, g.x);
    minY = Math.min(minY, g.y);
    maxX = Math.max(maxX, g.x + g.width);
    maxY = Math.max(maxY, g.y + g.height);
  }
  const spanW = Math.max(120, maxX - minX);
  const spanH = Math.max(120, maxY - minY);
  const availW = Math.max(200, stageWidth - padding * 2);
  const availH = Math.max(200, stageHeight - padding * 2);
  const zoom = clampCanvasZoom(Math.min(1.1, availW / spanW, availH / spanH));
  const panX = (stageWidth - spanW * zoom) / 2 - minX * zoom;
  const panY = (stageHeight - spanH * zoom) / 2 - minY * zoom;
  return { panX, panY, zoom };
}

/** Returns world-space socket coordinates for a port index on the left (`input`) or right (`output`) edge. */
export function socketWorldPosition(
  node: GraphNode,
  side: 'input' | 'output',
  portIndex: number,
  width = DEFAULT_NODE_WIDTH,
): CanvasPoint {
  const x = side === 'input' ? node.ui.x : node.ui.x + (node.ui.width ?? width);
  if (node.collapsed) {
    return { x, y: node.ui.y + NODE_HEADER_HEIGHT / 2 };
  }
  return {
    x,
    y: node.ui.y + NODE_HEADER_HEIGHT + portIndex * NODE_ROW_HEIGHT + NODE_ROW_HEIGHT / 2,
  };
}

/** Smooth horizontal cubic Bezier SVG path string connecting two world points. */
export function cubicBezierPath(from: CanvasPoint, to: CanvasPoint): string {
  const dx = Math.max(48, Math.abs(to.x - from.x) * 0.45);
  const c1x = from.x + dx;
  const c2x = to.x - dx;
  return `M ${String(from.x)} ${String(from.y)} C ${String(c1x)} ${String(from.y)}, ${String(c2x)} ${String(to.y)}, ${String(to.x)} ${String(to.y)}`;
}

/** Evaluates the t=0.5 midpoint along the horizontal cubic Bezier wire for midpoint markers and delete badges. */
export function cubicBezierMidpoint(from: CanvasPoint, to: CanvasPoint): CanvasPoint {
  const dx = Math.max(48, Math.abs(to.x - from.x) * 0.45);
  const c1x = from.x + dx;
  const c2x = to.x - dx;
  return {
    x: 0.125 * from.x + 0.375 * c1x + 0.375 * c2x + 0.125 * to.x,
    y: 0.5 * from.y + 0.5 * to.y,
  };
}

/** Returns the tangent angle in degrees at t=0.5 along `cubicBezierPath(from, to)` for directional flow arrows. */
export function cubicBezierMidpointAngle(from: CanvasPoint, to: CanvasPoint): number {
  const dx = Math.max(48, Math.abs(to.x - from.x) * 0.45);
  const tx = 1.5 * (to.x - from.x - dx);
  const ty = 1.5 * (to.y - from.y);
  return (Math.atan2(ty, tx) * 180) / Math.PI;
}
