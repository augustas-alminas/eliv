/* oxlint-disable prefer-readonly-parameter-types -- ReadonlyMap is immutable by contract */
import type {
  GraphDocument,
  GraphGroupModel,
  GraphNodeModel,
  GraphPoint,
  GraphRect,
  GraphSize,
  GraphViewport,
} from './types';

export const MIN_GRAPH_ZOOM = 0.25;
export const MAX_GRAPH_ZOOM = 2.5;
export const DEFAULT_NODE_WIDTH = 256;
export const DEFAULT_NODE_HEIGHT = 176;
export const COLLAPSED_NODE_HEIGHT = 32;
export const DEFAULT_GRID_SIZE = 20;

export const INITIAL_VIEWPORT: GraphViewport = { panX: 48, panY: 48, zoom: 1 };

export function clampZoom(zoom: number): number {
  if (!Number.isFinite(zoom)) return 1;
  return Math.min(MAX_GRAPH_ZOOM, Math.max(MIN_GRAPH_ZOOM, zoom));
}

export function screenToWorld(point: GraphPoint, viewport: GraphViewport): GraphPoint {
  return {
    x: (point.x - viewport.panX) / viewport.zoom,
    y: (point.y - viewport.panY) / viewport.zoom,
  };
}

export function worldToScreen(point: GraphPoint, viewport: GraphViewport): GraphPoint {
  return {
    x: point.x * viewport.zoom + viewport.panX,
    y: point.y * viewport.zoom + viewport.panY,
  };
}

/** Zooms around a screen-space anchor so the world point under the cursor stays stationary. */
export function zoomViewportAt(viewport: GraphViewport, anchor: GraphPoint, factor: number): GraphViewport {
  const nextZoom = clampZoom(viewport.zoom * factor);
  const world = screenToWorld(anchor, viewport);
  return {
    zoom: nextZoom,
    panX: anchor.x - world.x * nextZoom,
    panY: anchor.y - world.y * nextZoom,
  };
}

export function computeWheelViewport(
  event: Pick<WheelEvent, 'deltaMode' | 'deltaX' | 'deltaY' | 'clientX' | 'clientY' | 'shiftKey' | 'ctrlKey'>,
  hostRect: Pick<DOMRect, 'left' | 'top' | 'height'>,
  viewport: GraphViewport,
): GraphViewport {
  const unit = event.deltaMode === 1 ? 18 : event.deltaMode === 2 ? hostRect.height * 0.75 : 1;
  const dy = Math.max(-180, Math.min(180, event.deltaY * unit));
  const dx = Math.max(-180, Math.min(180, event.deltaX * unit));
  if (event.shiftKey && !event.ctrlKey) {
    return { ...viewport, panX: viewport.panX - (dx === 0 ? dy : dx) };
  }
  const anchor = { x: event.clientX - hostRect.left, y: event.clientY - hostRect.top };
  const factor = Math.exp(-dy * (event.ctrlKey ? 0.004 : 0.0014));
  return zoomViewportAt(viewport, anchor, factor);
}

export function snapValue(value: number, gridSize = DEFAULT_GRID_SIZE): number {
  if (gridSize <= 1) return Math.round(value);
  return Math.round(value / gridSize) * gridSize;
}

export function snapPoint(point: GraphPoint, enabled: boolean, gridSize = DEFAULT_GRID_SIZE): GraphPoint {
  if (!enabled) return point;
  return { x: snapValue(point.x, gridSize), y: snapValue(point.y, gridSize) };
}

export function normalizeRect(a: GraphPoint, b: GraphPoint): GraphRect {
  return {
    x: Math.min(a.x, b.x),
    y: Math.min(a.y, b.y),
    width: Math.abs(b.x - a.x),
    height: Math.abs(b.y - a.y),
  };
}

export function rectsIntersect(a: GraphRect, b: GraphRect): boolean {
  return a.x <= b.x + b.width && a.x + a.width >= b.x && a.y <= b.y + b.height && a.y + a.height >= b.y;
}

export function groupContainsNode(group: GraphGroupModel, node: GraphNodeModel): boolean {
  return node.x >= group.x && node.x <= group.x + group.width && node.y >= group.y && node.y <= group.y + group.height;
}

export function estimatedNodeRect(node: GraphNodeModel, measured?: GraphSize): GraphRect {
  const width = measured?.width ?? node.width ?? DEFAULT_NODE_WIDTH;
  const height =
    measured?.height ?? (node.collapsed === true ? COLLAPSED_NODE_HEIGHT : (node.height ?? DEFAULT_NODE_HEIGHT));
  return { x: node.x, y: node.y, width, height };
}

export function fallbackSocketPosition(
  node: GraphNodeModel,
  side: 'input' | 'output',
  portIndex: number,
  measured?: GraphSize,
): GraphPoint {
  const w = measured?.width ?? node.width ?? DEFAULT_NODE_WIDTH;
  const x = side === 'input' ? node.x : node.x + w;
  if (node.collapsed === true) return { x, y: node.y + COLLAPSED_NODE_HEIGHT / 2 };
  return { x, y: node.y + COLLAPSED_NODE_HEIGHT + 16 + portIndex * 24 };
}

export function computeGraphBounds(
  doc: GraphDocument,
  sizes: ReadonlyMap<string, GraphSize> = new Map(),
): GraphRect | null {
  if (doc.nodes.length === 0 && doc.groups.length === 0) return null;
  let minX = Number.POSITIVE_INFINITY;
  let minY = Number.POSITIVE_INFINITY;
  let maxX = Number.NEGATIVE_INFINITY;
  let maxY = Number.NEGATIVE_INFINITY;
  for (const node of doc.nodes) {
    const r = estimatedNodeRect(node, sizes.get(node.id));
    minX = Math.min(minX, r.x);
    minY = Math.min(minY, r.y);
    maxX = Math.max(maxX, r.x + r.width);
    maxY = Math.max(maxY, r.y + r.height);
  }
  for (const group of doc.groups) {
    minX = Math.min(minX, group.x);
    minY = Math.min(minY, group.y);
    maxX = Math.max(maxX, group.x + group.width);
    maxY = Math.max(maxY, group.y + group.height);
  }
  return { x: minX, y: minY, width: Math.max(120, maxX - minX), height: Math.max(120, maxY - minY) };
}

export function fitGraphToViewport(
  doc: GraphDocument,
  sizes: ReadonlyMap<string, GraphSize>,
  stageWidth: number,
  stageHeight: number,
  padding = 64,
): GraphViewport {
  const bounds = computeGraphBounds(doc, sizes);
  if (bounds === null) return INITIAL_VIEWPORT;
  const availW = Math.max(200, stageWidth - padding * 2);
  const availH = Math.max(180, stageHeight - padding * 2);
  const zoom = clampZoom(Math.min(1.05, availW / bounds.width, availH / bounds.height));
  return {
    zoom,
    panX: (stageWidth - bounds.width * zoom) / 2 - bounds.x * zoom,
    panY: (stageHeight - bounds.height * zoom) / 2 - bounds.y * zoom,
  };
}

export function cubicBezierPath(from: GraphPoint, to: GraphPoint): string {
  const dx = Math.max(48, Math.abs(to.x - from.x) * 0.45);
  return `M ${String(from.x)} ${String(from.y)} C ${String(from.x + dx)} ${String(from.y)}, ${String(to.x - dx)} ${String(to.y)}, ${String(to.x)} ${String(to.y)}`;
}

export function cubicBezierMidpoint(from: GraphPoint, to: GraphPoint): GraphPoint {
  const dx = Math.max(48, Math.abs(to.x - from.x) * 0.45);
  return {
    x: 0.125 * from.x + 0.375 * (from.x + dx) + 0.375 * (to.x - dx) + 0.125 * to.x,
    y: 0.5 * from.y + 0.5 * to.y,
  };
}

export function cubicBezierMidpointAngle(from: GraphPoint, to: GraphPoint): number {
  const dx = Math.max(48, Math.abs(to.x - from.x) * 0.45);
  return (Math.atan2(1.5 * (to.y - from.y), 1.5 * (to.x - from.x - dx)) * 180) / Math.PI;
}

export interface MinimapFrame {
  readonly scale: number;
  readonly ox: number;
  readonly oy: number;
  readonly vpX: number;
  readonly vpY: number;
  readonly vpW: number;
  readonly vpH: number;
}

export function computeMinimapFrame(
  doc: GraphDocument,
  sizes: ReadonlyMap<string, GraphSize>,
  viewport: GraphViewport,
  stageWidth: number,
  stageHeight: number,
  mapW = 176,
  mapH = 112,
  pad = 48,
): MinimapFrame {
  const raw = computeGraphBounds(doc, sizes) ?? { x: 0, y: 0, width: 640, height: 360 };
  const w = raw.width + pad * 2;
  const h = raw.height + pad * 2;
  const scale = Math.min(mapW / w, mapH / h);
  const ox = (mapW - w * scale) / 2 - (raw.x - pad) * scale;
  const oy = (mapH - h * scale) / 2 - (raw.y - pad) * scale;
  const tl = screenToWorld({ x: 0, y: 0 }, viewport);
  const br = screenToWorld({ x: stageWidth, y: stageHeight }, viewport);
  return {
    scale,
    ox,
    oy,
    vpX: tl.x * scale + ox,
    vpY: tl.y * scale + oy,
    vpW: Math.max(10, (br.x - tl.x) * scale),
    vpH: Math.max(8, (br.y - tl.y) * scale),
  };
}
