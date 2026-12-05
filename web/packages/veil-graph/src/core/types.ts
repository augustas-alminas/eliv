/** Domain-agnostic graph data model and visual tones aligned strictly with Veil's OKLCH scales. */

export type GraphTone = 'neutral' | 'accent' | 'ok' | 'warn' | 'fail' | 'info';
export type GraphNodeState = 'normal' | 'bypass' | 'mute';
export type GraphStepStatus = 'idle' | 'running' | 'ok' | 'warn' | 'fail' | 'skipped';
export type GraphPortKind = 'flow' | 'data';
export type GraphPortShape = 'circle' | 'square' | 'diamond' | 'flow';
export type GraphEdgeKind = 'flow' | 'data' | 'dashed' | 'dotted';

export const GRAPH_TONES: readonly GraphTone[] = ['neutral', 'accent', 'ok', 'warn', 'fail', 'info'];

export interface GraphPoint {
  readonly x: number;
  readonly y: number;
}

export interface GraphSize {
  readonly width: number;
  readonly height: number;
}

export interface GraphRect {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

export interface GraphViewport {
  readonly panX: number;
  readonly panY: number;
  readonly zoom: number;
}

export interface GraphPortDef {
  readonly id: string;
  readonly label: string;
  readonly side: 'input' | 'output';
  readonly kind: GraphPortKind;
  readonly typeId: string;
  readonly typeLabel?: string | undefined;
  readonly tone?: GraphTone | undefined;
  readonly shape?: GraphPortShape | undefined;
  readonly multi?: boolean | undefined;
  readonly hiddenAtRest?: boolean | undefined;
  readonly pill?: boolean | undefined;
}

export interface GraphNodeModel {
  readonly id: string;
  readonly title: string;
  readonly badge?: string | undefined;
  readonly x: number;
  readonly y: number;
  readonly width?: number | undefined;
  readonly height?: number | undefined;
  readonly tone?: GraphTone | undefined;
  readonly state?: GraphNodeState | undefined;
  readonly status?: GraphStepStatus | undefined;
  readonly collapsed?: boolean | undefined;
  readonly pinned?: boolean | undefined;
  readonly inputs: readonly GraphPortDef[];
  readonly outputs: readonly GraphPortDef[];
}

export interface GraphEdgeModel {
  readonly id: string;
  readonly from: string;
  readonly fromPort: string;
  readonly to: string;
  readonly toPort: string;
  readonly kind: GraphEdgeKind;
  readonly tone?: GraphTone | undefined;
  readonly active?: boolean | undefined;
  readonly pulsing?: boolean | undefined;
  readonly dimmed?: boolean | undefined;
}

export interface GraphGroupModel {
  readonly id: string;
  readonly title: string;
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
  readonly tone?: GraphTone | undefined;
  readonly state?: GraphNodeState | undefined;
}

export interface GraphDocument {
  readonly nodes: readonly GraphNodeModel[];
  readonly edges: readonly GraphEdgeModel[];
  readonly groups: readonly GraphGroupModel[];
}

export interface GraphWireSnap {
  readonly side: 'input' | 'output';
  readonly nodeId: string;
  readonly portId: string;
  readonly worldPos: GraphPoint;
}

export interface GraphWireDraft {
  readonly side: 'from_output' | 'from_input';
  readonly nodeId: string;
  readonly portId: string;
  readonly kind: GraphPortKind;
  readonly typeId: string;
  readonly tone: GraphTone;
  readonly startWorld: GraphPoint;
  readonly cursorWorld: GraphPoint;
  readonly snapTarget: GraphWireSnap | null;
}

export interface GraphHoveredSocket {
  readonly side: 'input' | 'output';
  readonly label: string;
  readonly kind: GraphPortKind;
  readonly typeLabel: string;
  readonly screenX: number;
  readonly screenY: number;
}

export interface GraphConnectionEndpoint {
  readonly nodeId: string;
  readonly portId: string;
  readonly kind: GraphPortKind;
  readonly typeId: string;
}

export type GraphCanConnect = (from: GraphConnectionEndpoint, to: GraphConnectionEndpoint) => boolean;

/** Maps a Veil GraphTone to its measured CSS custom property for strokes, pins, and sockets. */
export function toneDotVar(tone: GraphTone = 'neutral'): string {
  if (tone === 'accent') return 'var(--vl-accent-edge)';
  if (tone === 'ok') return 'var(--vl-ok-dot)';
  if (tone === 'warn') return 'var(--vl-warn-dot)';
  if (tone === 'fail') return 'var(--vl-fail-dot)';
  if (tone === 'info') return 'var(--vl-info-dot)';
  return 'var(--vl-line-control)';
}

/** Default strict connection rule when no custom TypeRegistry predicate is supplied. */
export function defaultCanConnect(from: GraphConnectionEndpoint, to: GraphConnectionEndpoint): boolean {
  if (from.nodeId === to.nodeId) return false;
  if (from.kind !== to.kind) return false;
  return from.typeId === to.typeId;
}
