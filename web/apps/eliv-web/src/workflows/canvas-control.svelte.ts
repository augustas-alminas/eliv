/* oxlint-disable prefer-readonly-parameter-types -- live pointer & graph mutation controller */
import {
  copyGraphSelection,
  deleteSelectionFromGraph,
  GraphHistory,
  groupSelectionIntoContainer,
  INITIAL_VIEWPORT,
  normalizeRect,
  packSelectionToSubgraph,
  pasteGraphClipboard,
  screenToWorld,
  setSelectionNodeState,
  unpackSubgraphNode,
  zoomViewportAt,
  type CanvasPoint,
  type CanvasRect,
  type CanvasViewport,
  type GraphClipboard,
  type GraphNode,
  type NodeDescriptor,
  type NodeState,
  type WorkflowCatalogSnapshot,
  type WorkflowGraph,
} from '$core';
import {
  appendDynamicBranchInGraph,
  applyColorToSelection,
  buildAddedNodeGraph,
  collectGroupDragOrigins,
  collectMarqueeNodeIds,
  collectNodeOrigins,
  patchNodeConfigInGraph,
  resizeEntityInGraph,
  togglePinOnSelection,
  translateOriginsInGraph,
  type CanvasDragState,
  type CanvasResizeState,
} from './canvas-mutations';
import {
  computeSpawnPoint,
  computeWheelViewport,
  finalizeWireDrag,
  findMagneticSocketTarget,
  fitMeasuredGraphToViewport,
  type HoveredSocketTip,
  type MeasuredNodeSize,
  type WireDragState,
} from './canvas-viewport-math';

export type { HoveredSocketTip, MeasuredNodeSize, WireDragState };

type Graph = WorkflowGraph;
type Catalog = WorkflowCatalogSnapshot | null;
type Offsets = ReadonlyMap<string, CanvasPoint>;
type GraphSink = (next: Graph) => void;

export class CanvasControl {
  viewport = $state<CanvasViewport>(INITIAL_VIEWPORT);
  selectedNodes = $state<ReadonlySet<string>>(new Set());
  selectedGroups = $state<ReadonlySet<string>>(new Set());
  selectedEdges = $state<ReadonlySet<string>>(new Set());
  snapToGrid = $state(true);
  spacePanHeld = $state(false);
  showMinimap = $state(true);
  showWires = $state(true);
  isPanning = $state(false);
  renamingNodeId = $state<string | null>(null);
  wireDrag = $state<WireDragState | null>(null);
  hoveredEdgeId = $state<string | null>(null);
  hoveredSocket = $state<HoveredSocketTip | null>(null);
  marquee = $state<CanvasRect | null>(null);
  subgraphStack = $state<readonly string[]>([]);
  clipboard = $state.raw<GraphClipboard | null>(null);
  statusMessage = $state<string | null>(null);
  stageWidth = $state(960);
  stageHeight = $state(600);
  readonly history = new GraphHistory(50);

  #lastPanScreen: CanvasPoint | null = null;
  lastPanMovedPx = 0;
  #dragMove: CanvasDragState | null = null;
  #resizeMove: CanvasResizeState | null = null;
  #marqueeStart: CanvasPoint | null = null;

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

  selectSingleNode(id: string, additive: boolean): void {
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
  selectAllNodes(graph: Graph): void {
    this.clearSelection();
    this.selectedNodes = new Set(graph.nodes.map((n) => n.id));
  }
  fitToStage(graph: Graph, w: number, h: number, sizes: ReadonlyMap<string, MeasuredNodeSize> = new Map()): void {
    if (w >= 40 && h >= 40) this.viewport = fitMeasuredGraphToViewport(graph, sizes, w, h);
  }
  zoomStep(factor: number, width: number, height: number): void {
    this.viewport = zoomViewportAt(this.viewport, { x: width / 2, y: height / 2 }, factor);
  }
  resetZoom(width: number, height: number): void {
    if (this.viewport.zoom !== 1) this.zoomStep(1 / this.viewport.zoom, width, height);
  }

  panToWorldCenter(world: CanvasPoint, width: number, height: number): void {
    this.viewport = {
      ...this.viewport,
      panX: width / 2 - world.x * this.viewport.zoom,
      panY: height / 2 - world.y * this.viewport.zoom,
    };
  }

  viewportSpawnPoint(graph: WorkflowGraph): CanvasPoint {
    return computeSpawnPoint(this.viewport, this.stageWidth, this.stageHeight, graph);
  }

  onWheel(event: WheelEvent, hostRect: DOMRect): void {
    event.preventDefault();
    this.viewport = computeWheelViewport(event, hostRect, this.viewport, zoomViewportAt);
  }

  #world(e: PointerEvent, r: DOMRect): CanvasPoint {
    return screenToWorld({ x: e.clientX - r.left, y: e.clientY - r.top }, this.viewport);
  }

  #commit(graph: WorkflowGraph, next: WorkflowGraph, onChange: GraphSink): void {
    this.history.push(graph);
    onChange(next);
  }

  startPan(event: PointerEvent): void {
    this.isPanning = true;
    this.lastPanMovedPx = 0;
    this.#lastPanScreen = { x: event.clientX, y: event.clientY };
  }

  startMarquee(event: PointerEvent, hostRect: DOMRect): void {
    const world = this.#world(event, hostRect);
    this.#marqueeStart = world;
    this.marquee = { x: world.x, y: world.y, width: 0, height: 0 };
  }

  startNodeDrag(e: PointerEvent, r: DOMRect, graph: Graph, nodeId: string, readOnly: boolean): void {
    if (readOnly) return;
    if (!this.selectedNodes.has(nodeId)) this.selectSingleNode(nodeId, e.shiftKey);
    const nodeOrigins = collectNodeOrigins(graph, this.selectedNodes);
    if (nodeOrigins.size > 0) {
      this.#dragMove = { startWorld: this.#world(e, r), nodeOrigins, groupOrigins: new Map(), snapshotPushed: false };
    }
  }

  startGroupDrag(e: PointerEvent, r: DOMRect, graph: Graph, groupId: string, readOnly: boolean): void {
    if (readOnly) return;
    const origins = collectGroupDragOrigins(graph, groupId);
    if (origins === null) return;
    this.selectGroup(groupId);
    this.#dragMove = { startWorld: this.#world(e, r), ...origins, snapshotPushed: false };
  }

  startResize(e: PointerEvent, r: DOMRect, kind: 'node' | 'group', id: string, origW: number, origH: number): void {
    this.#resizeMove = { kind, id, startWorld: this.#world(e, r), origW, origH, snapshotPushed: false };
  }

  startWireDrag(
    side: 'from_output' | 'from_input',
    nodeId: string,
    portId: string,
    typeId: string,
    start: CanvasPoint,
  ): void {
    this.hoveredSocket = null;
    this.wireDrag = { side, nodeId, portId, typeId, startWorld: start, cursorWorld: start, snapTarget: null };
  }

  #applyTransformMove(world: CanvasPoint, graph: Graph, onChange: GraphSink): void {
    if (this.#resizeMove !== null) {
      const r = this.#resizeMove;
      if (!r.snapshotPushed) {
        this.history.push(graph);
        this.#resizeMove = { ...r, snapshotPushed: true };
      }
      onChange(
        resizeEntityInGraph(graph, r.kind, r.id, r.origW, r.origH, world.x - r.startWorld.x, world.y - r.startWorld.y),
      );
    } else if (this.#dragMove !== null) {
      const d = this.#dragMove;
      if (!d.snapshotPushed) {
        this.history.push(graph);
        this.#dragMove = { ...d, snapshotPushed: true };
      }
      const dx = world.x - d.startWorld.x;
      const dy = world.y - d.startWorld.y;
      onChange(translateOriginsInGraph(graph, d.nodeOrigins, d.groupOrigins, dx, dy, this.snapToGrid));
    }
  }

  onPointerMove(
    e: PointerEvent,
    r: DOMRect,
    graph: Graph,
    offsets: Offsets,
    catalog: Catalog,
    onChange: GraphSink,
  ): void {
    if (this.#lastPanScreen !== null) {
      const dx = e.clientX - this.#lastPanScreen.x;
      const dy = e.clientY - this.#lastPanScreen.y;
      this.lastPanMovedPx += Math.hypot(dx, dy);
      this.#lastPanScreen = { x: e.clientX, y: e.clientY };
      this.viewport = { ...this.viewport, panX: this.viewport.panX + dx, panY: this.viewport.panY + dy };
      return;
    }
    const world = this.#world(e, r);
    if (this.wireDrag !== null) {
      const radius = 28 / Math.max(0.35, this.viewport.zoom);
      const snapTarget = findMagneticSocketTarget(this.wireDrag, world, radius, graph, offsets, catalog);
      this.wireDrag = { ...this.wireDrag, cursorWorld: world, snapTarget };
      return;
    }
    if (this.#marqueeStart !== null) {
      this.marquee = normalizeRect(this.#marqueeStart, world);
      return;
    }
    this.#applyTransformMove(world, graph, onChange);
  }

  #clearActivePointers(): void {
    this.isPanning = false;
    this.#lastPanScreen = null;
    this.#dragMove = null;
    this.#resizeMove = null;
  }

  cancelInteractions(): void {
    this.#clearActivePointers();
    this.spacePanHeld = false;
    this.#marqueeStart = null;
    this.marquee = null;
    this.wireDrag = null;
  }

  onPointerUp(graph: Graph, catalog: Catalog, onChange: GraphSink, onDropWire?: (drag: WireDragState) => void): void {
    this.#clearActivePointers();
    if (this.#marqueeStart !== null && this.marquee !== null) {
      this.clearSelection();
      this.selectedNodes = collectMarqueeNodeIds(graph, this.marquee, catalog);
      this.#marqueeStart = null;
      this.marquee = null;
    }
    if (this.wireDrag !== null) {
      const res = finalizeWireDrag(this.wireDrag, this.viewport.zoom, graph, catalog);
      this.wireDrag = null;
      if (res.graph !== undefined) {
        this.statusMessage = null;
        this.#commit(graph, res.graph, onChange);
      } else if (res.error !== undefined) {
        this.statusMessage = res.error;
      } else if (res.openPicker !== undefined) {
        onDropWire?.(res.openPicker);
      }
    }
  }

  addNode(
    graph: Graph,
    desc: NodeDescriptor,
    pos: CanvasPoint,
    onChange: GraphSink,
    wire: WireDragState | null = null,
    catalog: Catalog = null,
  ): GraphNode {
    const res = buildAddedNodeGraph(graph, desc, pos, this.snapToGrid, wire, catalog);
    this.#commit(graph, res.graph, onChange);
    this.selectSingleNode(res.node.id, false);
    return res.node;
  }

  updateNodeConfig(graph: WorkflowGraph, nodeId: string, key: string, value: unknown, onChange: GraphSink): void {
    this.#commit(graph, patchNodeConfigInGraph(graph, nodeId, key, value), onChange);
  }

  addDynamicBranch(graph: WorkflowGraph, nodeId: string, onChange: GraphSink): void {
    const next = appendDynamicBranchInGraph(graph, nodeId);
    if (next !== null) this.#commit(graph, next, onChange);
  }

  disconnectEdge(graph: WorkflowGraph, edgeId: string, onChange: GraphSink): void {
    this.#commit(graph, { ...graph, edges: graph.edges.filter((e) => e.id !== edgeId) }, onChange);
    this.clearSelection();
  }

  deleteSelection(graph: WorkflowGraph, onChange: GraphSink): void {
    if (!this.hasSelection) return;
    this.#commit(
      graph,
      deleteSelectionFromGraph(graph, this.selectedNodes, this.selectedGroups, this.selectedEdges),
      onChange,
    );
    this.clearSelection();
  }

  applyState(graph: WorkflowGraph, state: NodeState, onChange: GraphSink): void {
    if (this.selectedNodes.size > 0 || this.selectedGroups.size > 0) {
      this.#commit(graph, setSelectionNodeState(graph, this.selectedNodes, this.selectedGroups, state), onChange);
    }
  }

  applyColor(graph: WorkflowGraph, color: string | null, onChange: GraphSink): void {
    this.#commit(graph, applyColorToSelection(graph, this.selectedNodes, this.selectedGroups, color), onChange);
  }

  togglePin(graph: WorkflowGraph, onChange: GraphSink): void {
    this.#commit(graph, togglePinOnSelection(graph, this.selectedNodes, this.selectedGroups), onChange);
  }

  groupSelection(graph: WorkflowGraph, onChange: GraphSink): void {
    const res = groupSelectionIntoContainer(graph, this.selectedNodes);
    if (res.groupId === null) return;
    this.#commit(graph, res.graph, onChange);
    this.selectGroup(res.groupId);
  }

  packSubgraph(graph: WorkflowGraph, catalog: WorkflowCatalogSnapshot | null, onChange: GraphSink): void {
    const res = packSelectionToSubgraph(graph, this.selectedNodes, catalog);
    if (res.subgraphNodeId === null) {
      this.statusMessage = 'Select at least 2 nodes to convert into a subgraph';
      return;
    }
    this.statusMessage = null;
    this.#commit(graph, res.graph, onChange);
    this.selectSingleNode(res.subgraphNodeId, false);
  }

  unpackSelectedSubgraph(graph: WorkflowGraph, onChange: GraphSink): void {
    if (this.primaryNodeId === null) return;
    this.#commit(graph, unpackSubgraphNode(graph, this.primaryNodeId), onChange);
    this.clearSelection();
  }

  copySelection(graph: WorkflowGraph): void {
    if (this.selectedNodes.size > 0) this.clipboard = copyGraphSelection(graph, this.selectedNodes);
  }
  pasteSelection(graph: WorkflowGraph, onChange: GraphSink): void {
    if (this.clipboard === null) return;
    const res = pasteGraphClipboard(graph, this.clipboard, 40);
    this.#commit(graph, res.graph, onChange);
    this.selectedNodes = new Set(res.pastedIds);
  }
  duplicateSelection(graph: WorkflowGraph, onChange: GraphSink): void {
    if (this.selectedNodes.size === 0) return;
    const res = pasteGraphClipboard(graph, copyGraphSelection(graph, this.selectedNodes), 36);
    this.#commit(graph, res.graph, onChange);
    this.selectedNodes = new Set(res.pastedIds);
  }
  undo(graph: WorkflowGraph, onChange: GraphSink): void {
    const prev = this.history.undo(graph);
    if (prev !== null) onChange(prev);
  }
  redo(graph: WorkflowGraph, onChange: GraphSink): void {
    const next = this.history.redo(graph);
    if (next !== null) onChange(next);
  }
}
