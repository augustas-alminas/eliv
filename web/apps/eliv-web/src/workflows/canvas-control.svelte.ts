/* oxlint-disable prefer-readonly-parameter-types -- live pointer & graph mutation controller */
import {
  copyGraphSelection,
  deleteSelectionFromGraph,
  fitGraphToViewport,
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
  resolveWireDropConnection,
  togglePinOnSelection,
  translateOriginsInGraph,
  type CanvasDragState,
  type CanvasResizeState,
  type HoveredSocketTip,
  type WireDragState,
} from './canvas-mutations';

export type { HoveredSocketTip, WireDragState };

type GraphSink = (next: WorkflowGraph) => void;

export class CanvasControl {
  viewport = $state<CanvasViewport>(INITIAL_VIEWPORT);
  selectedNodes = $state<ReadonlySet<string>>(new Set());
  selectedGroups = $state<ReadonlySet<string>>(new Set());
  selectedEdges = $state<ReadonlySet<string>>(new Set());
  snapToGrid = $state(true);
  toolMode = $state<'select' | 'pan'>('select');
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
  readonly history = new GraphHistory(50);

  #panStart: { readonly screen: CanvasPoint; readonly orig: CanvasViewport } | null = null;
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

  fitToStage(graph: WorkflowGraph, width: number, height: number): void {
    if (width >= 40 && height >= 40) this.viewport = fitGraphToViewport(graph.nodes, graph.groups, width, height);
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

  onWheel(event: WheelEvent, hostRect: DOMRect): void {
    event.preventDefault();
    const anchor = { x: event.clientX - hostRect.left, y: event.clientY - hostRect.top };
    this.viewport = zoomViewportAt(this.viewport, anchor, event.deltaY < 0 ? 1.1 : 1 / 1.1);
  }

  startPan(event: PointerEvent): void {
    this.isPanning = true;
    this.#panStart = { screen: { x: event.clientX, y: event.clientY }, orig: this.viewport };
  }

  #world(e: PointerEvent, r: DOMRect): CanvasPoint {
    return screenToWorld({ x: e.clientX - r.left, y: e.clientY - r.top }, this.viewport);
  }

  startMarquee(event: PointerEvent, hostRect: DOMRect): void {
    const world = this.#world(event, hostRect);
    this.#marqueeStart = world;
    this.marquee = { x: world.x, y: world.y, width: 0, height: 0 };
  }

  startNodeDrag(event: PointerEvent, hostRect: DOMRect, graph: WorkflowGraph, nodeId: string, readOnly: boolean): void {
    if (readOnly) return;
    if (!this.selectedNodes.has(nodeId)) this.selectSingleNode(nodeId, event.shiftKey);
    const nodeOrigins = collectNodeOrigins(graph, this.selectedNodes);
    if (nodeOrigins.size === 0) return;
    this.#dragMove = {
      startWorld: this.#world(event, hostRect),
      nodeOrigins,
      groupOrigins: new Map(),
      snapshotPushed: false,
    };
  }

  startGroupDrag(
    event: PointerEvent,
    hostRect: DOMRect,
    graph: WorkflowGraph,
    groupId: string,
    readOnly: boolean,
  ): void {
    if (readOnly) return;
    const origins = collectGroupDragOrigins(graph, groupId);
    if (origins === null) return;
    this.selectGroup(groupId);
    this.#dragMove = { startWorld: this.#world(event, hostRect), ...origins, snapshotPushed: false };
  }

  startResize(
    event: PointerEvent,
    hostRect: DOMRect,
    kind: 'node' | 'group',
    id: string,
    origW: number,
    origH: number,
  ): void {
    this.#resizeMove = { kind, id, startWorld: this.#world(event, hostRect), origW, origH, snapshotPushed: false };
  }

  startWireDrag(
    side: 'from_output' | 'from_input',
    nodeId: string,
    portId: string,
    typeId: string,
    startWorld: CanvasPoint,
  ): void {
    this.hoveredSocket = null;
    this.wireDrag = { side, nodeId, portId, typeId, startWorld, cursorWorld: startWorld };
  }

  onPointerMove(event: PointerEvent, hostRect: DOMRect, graph: WorkflowGraph, onChange: GraphSink): void {
    if (this.#panStart !== null) {
      this.viewport = {
        ...this.#panStart.orig,
        panX: this.#panStart.orig.panX + (event.clientX - this.#panStart.screen.x),
        panY: this.#panStart.orig.panY + (event.clientY - this.#panStart.screen.y),
      };
      return;
    }
    const world = screenToWorld({ x: event.clientX - hostRect.left, y: event.clientY - hostRect.top }, this.viewport);
    if (this.wireDrag !== null) {
      this.wireDrag = { ...this.wireDrag, cursorWorld: world };
      return;
    }
    if (this.#marqueeStart !== null) {
      this.marquee = normalizeRect(this.#marqueeStart, world);
      return;
    }
    if (this.#resizeMove !== null) {
      const r = this.#resizeMove;
      if (!r.snapshotPushed) {
        this.history.push(graph);
        this.#resizeMove = { ...r, snapshotPushed: true };
      }
      onChange(
        resizeEntityInGraph(graph, r.kind, r.id, r.origW, r.origH, world.x - r.startWorld.x, world.y - r.startWorld.y),
      );
      return;
    }
    if (this.#dragMove !== null) {
      const d = this.#dragMove;
      if (!d.snapshotPushed) {
        this.history.push(graph);
        this.#dragMove = { ...d, snapshotPushed: true };
      }
      onChange(
        translateOriginsInGraph(
          graph,
          d.nodeOrigins,
          d.groupOrigins,
          world.x - d.startWorld.x,
          world.y - d.startWorld.y,
          this.snapToGrid,
        ),
      );
    }
  }

  onPointerUp(
    graph: WorkflowGraph,
    catalog: WorkflowCatalogSnapshot | null,
    onDropEmptyWire?: (drag: WireDragState) => void,
  ): void {
    this.isPanning = false;
    this.#panStart = null;
    this.#dragMove = null;
    this.#resizeMove = null;
    if (this.#marqueeStart !== null && this.marquee !== null) {
      this.selectedNodes = collectMarqueeNodeIds(graph, this.marquee, catalog);
      this.selectedGroups = new Set();
      this.selectedEdges = new Set();
      this.#marqueeStart = null;
      this.marquee = null;
    }
    if (this.wireDrag !== null) {
      const pending = this.wireDrag;
      this.wireDrag = null;
      onDropEmptyWire?.(pending);
    }
  }

  completeWireDrop(
    targetSide: 'input' | 'output',
    targetNodeId: string,
    targetPortId: string,
    graph: WorkflowGraph,
    catalog: WorkflowCatalogSnapshot | null,
    onChange: GraphSink,
  ): void {
    const drag = this.wireDrag;
    this.wireDrag = null;
    if (drag === null) return;
    const res = resolveWireDropConnection(drag, targetSide, targetNodeId, targetPortId, graph, catalog);
    if (res.error !== null) {
      this.statusMessage = res.error;
      return;
    }
    this.history.push(graph);
    this.statusMessage = null;
    onChange(res.graph);
  }

  addNode(
    graph: WorkflowGraph,
    desc: NodeDescriptor,
    worldPos: CanvasPoint,
    onChange: GraphSink,
    pendingWire: WireDragState | null = null,
    catalog: WorkflowCatalogSnapshot | null = null,
  ): GraphNode {
    this.history.push(graph);
    const res = buildAddedNodeGraph(graph, desc, worldPos, this.snapToGrid, pendingWire, catalog);
    onChange(res.graph);
    this.selectSingleNode(res.node.id, false);
    return res.node;
  }

  updateNodeConfig(graph: WorkflowGraph, nodeId: string, key: string, value: unknown, onChange: GraphSink): void {
    this.history.push(graph);
    onChange(patchNodeConfigInGraph(graph, nodeId, key, value));
  }

  addDynamicBranch(graph: WorkflowGraph, nodeId: string, onChange: GraphSink): void {
    const next = appendDynamicBranchInGraph(graph, nodeId);
    if (next === null) return;
    this.history.push(graph);
    onChange(next);
  }

  disconnectEdge(graph: WorkflowGraph, edgeId: string, onChange: GraphSink): void {
    this.history.push(graph);
    onChange({ ...graph, edges: graph.edges.filter((e) => e.id !== edgeId) });
    this.clearSelection();
  }

  deleteSelection(graph: WorkflowGraph, onChange: GraphSink): void {
    if (!this.hasSelection) return;
    this.history.push(graph);
    onChange(deleteSelectionFromGraph(graph, this.selectedNodes, this.selectedGroups, this.selectedEdges));
    this.clearSelection();
  }

  applyState(graph: WorkflowGraph, state: NodeState, onChange: GraphSink): void {
    if (this.selectedNodes.size === 0 && this.selectedGroups.size === 0) return;
    this.history.push(graph);
    onChange(setSelectionNodeState(graph, this.selectedNodes, this.selectedGroups, state));
  }

  applyColor(graph: WorkflowGraph, color: string | null, onChange: GraphSink): void {
    this.history.push(graph);
    onChange(applyColorToSelection(graph, this.selectedNodes, this.selectedGroups, color));
  }

  togglePin(graph: WorkflowGraph, onChange: GraphSink): void {
    this.history.push(graph);
    onChange(togglePinOnSelection(graph, this.selectedNodes, this.selectedGroups));
  }

  groupSelection(graph: WorkflowGraph, onChange: GraphSink): void {
    const res = groupSelectionIntoContainer(graph, this.selectedNodes);
    if (res.groupId === null) return;
    this.history.push(graph);
    onChange(res.graph);
    this.selectGroup(res.groupId);
  }

  packSubgraph(graph: WorkflowGraph, catalog: WorkflowCatalogSnapshot | null, onChange: GraphSink): void {
    const res = packSelectionToSubgraph(graph, this.selectedNodes, catalog);
    if (res.subgraphNodeId === null) {
      this.statusMessage = 'Select at least 2 nodes to convert into a subgraph';
      return;
    }
    this.history.push(graph);
    this.statusMessage = null;
    onChange(res.graph);
    this.selectSingleNode(res.subgraphNodeId, false);
  }

  unpackSelectedSubgraph(graph: WorkflowGraph, onChange: GraphSink): void {
    if (this.primaryNodeId === null) return;
    this.history.push(graph);
    onChange(unpackSubgraphNode(graph, this.primaryNodeId));
    this.clearSelection();
  }

  copySelection(graph: WorkflowGraph): void {
    if (this.selectedNodes.size > 0) this.clipboard = copyGraphSelection(graph, this.selectedNodes);
  }

  pasteSelection(graph: WorkflowGraph, onChange: GraphSink): void {
    if (this.clipboard === null) return;
    this.history.push(graph);
    const res = pasteGraphClipboard(graph, this.clipboard, 40);
    onChange(res.graph);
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
