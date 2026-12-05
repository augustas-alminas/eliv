/* oxlint-disable prefer-readonly-parameter-types -- live pointer & viewport controller */
import {
  computeWheelViewport,
  fitGraphToViewport,
  INITIAL_VIEWPORT,
  normalizeRect,
  screenToWorld,
  zoomViewportAt,
} from './geometry';
import {
  buildRenderedEdges,
  collectGroupDragTargets,
  collectNodesInMarquee,
  findMagneticSnap,
  translateOrigins,
  type RenderedEdge,
} from './wire-math';
import {
  defaultCanConnect,
  type GraphCanConnect,
  type GraphDocument,
  type GraphHoveredSocket,
  type GraphPoint,
  type GraphPortDef,
  type GraphRect,
  type GraphSize,
  type GraphViewport,
  type GraphWireDraft,
} from './types';

export interface GraphInteractionCallbacks {
  readonly canConnect?: GraphCanConnect | undefined;
  readonly onMoveNodes?:
    | ((
        positions: ReadonlyMap<string, GraphPoint>,
        groupPositions: ReadonlyMap<string, GraphPoint>,
        firstFrame: boolean,
      ) => void)
    | undefined;
  readonly onResizeEntity?:
    | ((kind: 'node' | 'group', id: string, width: number, height: number, firstFrame: boolean) => void)
    | undefined;
  readonly onConnect?:
    | ((fromNodeId: string, fromPortId: string, toNodeId: string, toPortId: string) => void)
    | undefined;
  readonly onDropWireEmpty?: ((draft: GraphWireDraft, screenPos: GraphPoint) => void) | undefined;
}

interface DragState {
  readonly startWorld: GraphPoint;
  readonly nodeOrigins: ReadonlyMap<string, GraphPoint>;
  readonly groupOrigins: ReadonlyMap<string, GraphPoint>;
  moved: boolean;
}

interface ResizeState {
  readonly kind: 'node' | 'group';
  readonly id: string;
  readonly startWorld: GraphPoint;
  readonly origW: number;
  readonly origH: number;
  moved: boolean;
}

/** Reactive viewport, selection, drag, resize, marquee, and magnetic wire controller for GraphCanvas. */
export class GraphCanvasControl {
  viewport = $state<GraphViewport>(INITIAL_VIEWPORT);
  selectedNodes = $state<ReadonlySet<string>>(new Set());
  selectedGroups = $state<ReadonlySet<string>>(new Set());
  selectedEdges = $state<ReadonlySet<string>>(new Set());
  snapToGrid = $state(true);
  spacePanHeld = $state(false);
  showMinimap = $state(true);
  showWires = $state(true);
  isPanning = $state(false);
  renamingNodeId = $state<string | null>(null);
  wireDraft = $state<GraphWireDraft | null>(null);
  hoveredEdgeId = $state<string | null>(null);
  hoveredSocket = $state<GraphHoveredSocket | null>(null);
  marquee = $state<GraphRect | null>(null);
  stageWidth = $state(960);
  stageHeight = $state(600);
  socketOffsets = $state.raw<ReadonlyMap<string, GraphPoint>>(new Map());
  nodeSizes = $state.raw<ReadonlyMap<string, GraphSize>>(new Map());

  #lastPanScreen: GraphPoint | null = null;
  #lastPanMovedPx = 0;
  #drag: DragState | null = null;
  #resize: ResizeState | null = null;
  #marqueeStart: GraphPoint | null = null;
  #prevClick: { readonly x: number; readonly y: number; readonly at: number } | null = null;
  #allowDblClick = false;

  get primaryNodeId(): string | null {
    return this.selectedNodes.size === 1 ? ([...this.selectedNodes][0] ?? null) : null;
  }

  get primaryGroupId(): string | null {
    return this.selectedGroups.size === 1 ? ([...this.selectedGroups][0] ?? null) : null;
  }

  get hasSelection(): boolean {
    return this.selectedNodes.size > 0 || this.selectedGroups.size > 0 || this.selectedEdges.size > 0;
  }

  clearSelection(): void {
    this.selectedNodes = new Set();
    this.selectedGroups = new Set();
    this.selectedEdges = new Set();
    this.renamingNodeId = null;
  }

  selectNode(id: string, additive = false): void {
    if (additive) {
      const next = new Set(this.selectedNodes);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      this.selectedNodes = next;
      return;
    }
    this.clearSelection();
    this.selectedNodes = new Set([id]);
  }

  selectGroup(id: string): void {
    this.clearSelection();
    this.selectedGroups = new Set([id]);
  }

  selectEdge(id: string): void {
    this.clearSelection();
    this.selectedEdges = new Set([id]);
  }

  fitToStage(doc: GraphDocument): void {
    if (this.stageWidth >= 40 && this.stageHeight >= 40) {
      this.viewport = fitGraphToViewport(doc, this.nodeSizes, this.stageWidth, this.stageHeight);
    }
  }

  zoomStep(factor: number): void {
    this.viewport = zoomViewportAt(this.viewport, { x: this.stageWidth / 2, y: this.stageHeight / 2 }, factor);
  }

  resetZoom(): void {
    if (this.viewport.zoom !== 1) this.zoomStep(1 / this.viewport.zoom);
  }

  panToWorldCenter(world: GraphPoint): void {
    this.viewport = {
      ...this.viewport,
      panX: this.stageWidth / 2 - world.x * this.viewport.zoom,
      panY: this.stageHeight / 2 - world.y * this.viewport.zoom,
    };
  }

  onWheel(event: WheelEvent, hostRect: DOMRect): void {
    event.preventDefault();
    this.viewport = computeWheelViewport(event, hostRect, this.viewport);
  }

  measureLayout(hostEl: HTMLElement | null): void {
    if (hostEl === null) return;
    const hostRect = hostEl.getBoundingClientRect();
    if (hostRect.width > 0 && hostRect.height > 0) {
      this.stageWidth = hostRect.width;
      this.stageHeight = hostRect.height;
    }
    const zoom = this.viewport.zoom;
    const nextOffsets = new Map<string, GraphPoint>();
    const nextSizes = new Map<string, GraphSize>();
    for (const nodeEl of hostEl.querySelectorAll<HTMLElement>('[data-vg-node-id]')) {
      const nid = nodeEl.dataset['vgNodeId'];
      const nodeRect = nodeEl.getBoundingClientRect();
      if (nid !== undefined) nextSizes.set(nid, { width: nodeRect.width / zoom, height: nodeRect.height / zoom });
      for (const btn of nodeEl.querySelectorAll<HTMLElement>('[data-vg-socket-key]')) {
        const key = btn.dataset['vgSocketKey'];
        if (key === undefined) continue;
        const r = btn.getBoundingClientRect();
        nextOffsets.set(key, {
          x: (r.left + r.width / 2 - nodeRect.left) / zoom,
          y: (r.top + r.height / 2 - nodeRect.top) / zoom,
        });
      }
    }
    this.socketOffsets = nextOffsets;
    this.nodeSizes = nextSizes;
  }

  renderedEdges(doc: GraphDocument): readonly RenderedEdge[] {
    return buildRenderedEdges(
      doc,
      this.socketOffsets,
      this.nodeSizes,
      this.selectedNodes,
      this.selectedEdges,
      this.hoveredEdgeId,
    );
  }

  startPan(event: PointerEvent): void {
    this.isPanning = true;
    this.#lastPanMovedPx = 0;
    this.#lastPanScreen = { x: event.clientX, y: event.clientY };
  }

  startMarquee(event: PointerEvent, hostRect: DOMRect): void {
    const world = this.#world(event, hostRect);
    this.#marqueeStart = world;
    this.marquee = { x: world.x, y: world.y, width: 0, height: 0 };
  }

  startNodeDrag(event: PointerEvent, hostRect: DOMRect, doc: GraphDocument, nodeId: string, readonly: boolean): void {
    if (readonly) return;
    if (!this.selectedNodes.has(nodeId)) this.selectNode(nodeId, event.shiftKey);
    const nodeOrigins = new Map<string, GraphPoint>();
    for (const node of doc.nodes) {
      if (this.selectedNodes.has(node.id) && node.pinned !== true) nodeOrigins.set(node.id, { x: node.x, y: node.y });
    }
    if (nodeOrigins.size > 0) {
      this.#drag = { startWorld: this.#world(event, hostRect), nodeOrigins, groupOrigins: new Map(), moved: false };
    }
  }

  startGroupDrag(event: PointerEvent, hostRect: DOMRect, doc: GraphDocument, groupId: string, readonly: boolean): void {
    if (readonly) return;
    const origins = collectGroupDragTargets(doc, groupId);
    if (origins === null) return;
    this.selectGroup(groupId);
    this.#drag = { startWorld: this.#world(event, hostRect), ...origins, moved: false };
  }

  startResize(
    event: PointerEvent,
    hostRect: DOMRect,
    kind: 'node' | 'group',
    id: string,
    origW: number,
    origH: number,
  ): void {
    this.#resize = { kind, id, startWorld: this.#world(event, hostRect), origW, origH, moved: false };
  }

  startWireDrag(nodeId: string, port: GraphPortDef, startWorld: GraphPoint): void {
    this.hoveredSocket = null;
    this.wireDraft = {
      side: port.side === 'output' ? 'from_output' : 'from_input',
      nodeId,
      portId: port.id,
      kind: port.kind,
      typeId: port.typeId,
      tone: port.tone ?? (port.kind === 'flow' ? 'neutral' : 'info'),
      startWorld,
      cursorWorld: startWorld,
      snapTarget: null,
    };
  }

  onPointerMove(event: PointerEvent, hostRect: DOMRect, doc: GraphDocument, cb: GraphInteractionCallbacks): void {
    if (this.#lastPanScreen !== null) {
      const dx = event.clientX - this.#lastPanScreen.x;
      const dy = event.clientY - this.#lastPanScreen.y;
      this.#lastPanMovedPx += Math.hypot(dx, dy);
      this.#lastPanScreen = { x: event.clientX, y: event.clientY };
      this.viewport = { ...this.viewport, panX: this.viewport.panX + dx, panY: this.viewport.panY + dy };
      return;
    }
    const world = this.#world(event, hostRect);
    if (this.wireDraft !== null) {
      const radius = 28 / Math.max(0.35, this.viewport.zoom);
      const snapTarget = findMagneticSnap(
        this.wireDraft,
        world,
        radius,
        doc,
        this.socketOffsets,
        this.nodeSizes,
        cb.canConnect ?? defaultCanConnect,
      );
      this.wireDraft = { ...this.wireDraft, cursorWorld: world, snapTarget };
      return;
    }
    if (this.#marqueeStart !== null) {
      this.marquee = normalizeRect(this.#marqueeStart, world);
      return;
    }
    this.#applyMoveOrResize(world, cb);
  }

  onPointerUp(event: PointerEvent, doc: GraphDocument, cb: GraphInteractionCallbacks): void {
    this.#recordStationaryClick(event);
    this.#clearDragState();
    if (this.#marqueeStart !== null && this.marquee !== null) {
      this.clearSelection();
      this.selectedNodes = collectNodesInMarquee(doc, this.marquee, this.nodeSizes);
      this.#marqueeStart = null;
      this.marquee = null;
    }
    if (this.wireDraft !== null) {
      const draft = this.wireDraft;
      this.wireDraft = null;
      this.#finishWire(draft, { x: event.clientX, y: event.clientY }, cb);
    }
  }

  consumeStationaryDoubleClick(): boolean {
    if (!this.#allowDblClick) return false;
    this.#allowDblClick = false;
    return true;
  }

  cancelInteractions(): void {
    this.#clearDragState();
    this.spacePanHeld = false;
    this.#marqueeStart = null;
    this.marquee = null;
    this.wireDraft = null;
  }

  setHoveredSocket(el: HTMLElement | null, hostEl: HTMLElement | null, port: GraphPortDef | null): void {
    if (el === null || hostEl === null || port === null || this.wireDraft !== null) {
      this.hoveredSocket = null;
      return;
    }
    const hostRect = hostEl.getBoundingClientRect();
    const r = el.getBoundingClientRect();
    this.hoveredSocket = {
      side: port.side,
      label: port.label,
      kind: port.kind,
      typeLabel: port.typeLabel ?? (port.kind === 'flow' ? 'Run flow' : port.typeId),
      screenX: port.side === 'input' ? r.left - hostRect.left - 8 : r.right - hostRect.left + 8,
      screenY: r.top + r.height / 2 - hostRect.top,
    };
  }

  #world(event: PointerEvent, hostRect: DOMRect): GraphPoint {
    return screenToWorld({ x: event.clientX - hostRect.left, y: event.clientY - hostRect.top }, this.viewport);
  }

  #applyMoveOrResize(world: GraphPoint, cb: GraphInteractionCallbacks): void {
    if (this.#resize !== null) {
      const first = !this.#resize.moved;
      this.#resize.moved = true;
      const minW = this.#resize.kind === 'group' ? 180 : 200;
      const minH = this.#resize.kind === 'group' ? 120 : 100;
      const w = Math.max(minW, Math.round(this.#resize.origW + (world.x - this.#resize.startWorld.x)));
      const h = Math.max(minH, Math.round(this.#resize.origH + (world.y - this.#resize.startWorld.y)));
      cb.onResizeEntity?.(this.#resize.kind, this.#resize.id, w, h, first);
    } else if (this.#drag !== null) {
      const first = !this.#drag.moved;
      this.#drag.moved = true;
      const dx = world.x - this.#drag.startWorld.x;
      const dy = world.y - this.#drag.startWorld.y;
      cb.onMoveNodes?.(
        translateOrigins(this.#drag.nodeOrigins, dx, dy, this.snapToGrid),
        translateOrigins(this.#drag.groupOrigins, dx, dy, this.snapToGrid),
        first,
      );
    }
  }

  #finishWire(draft: GraphWireDraft, screenPos: GraphPoint, cb: GraphInteractionCallbacks): void {
    if (draft.snapTarget !== null) {
      if (draft.side === 'from_output') {
        cb.onConnect?.(draft.nodeId, draft.portId, draft.snapTarget.nodeId, draft.snapTarget.portId);
      } else {
        cb.onConnect?.(draft.snapTarget.nodeId, draft.snapTarget.portId, draft.nodeId, draft.portId);
      }
      return;
    }
    const distPx =
      Math.hypot(draft.cursorWorld.x - draft.startWorld.x, draft.cursorWorld.y - draft.startWorld.y) *
      this.viewport.zoom;
    if (distPx >= 18) cb.onDropWireEmpty?.(draft, screenPos);
  }

  #recordStationaryClick(event: PointerEvent): void {
    if (this.isPanning && this.#lastPanMovedPx <= 5) {
      const now = Date.now();
      this.#allowDblClick =
        this.#prevClick !== null &&
        now - this.#prevClick.at <= 450 &&
        Math.hypot(event.clientX - this.#prevClick.x, event.clientY - this.#prevClick.y) <= 10;
      this.#prevClick = { x: event.clientX, y: event.clientY, at: now };
    } else {
      this.#allowDblClick = false;
      this.#prevClick = null;
    }
  }

  #clearDragState(): void {
    this.isPanning = false;
    this.#lastPanScreen = null;
    this.#drag = null;
    this.#resize = null;
  }
}
