/* oxlint-disable prefer-readonly-parameter-types -- live pointer & graph mutation controller */
import {
  connectGraphPorts,
  copyGraphSelection,
  createNodeFromDescriptor,
  deleteSelectionFromGraph,
  fitGraphToViewport,
  GraphHistory,
  groupSelectionIntoContainer,
  INITIAL_VIEWPORT,
  nodeBounds,
  nodesInsideGroup,
  normalizeRect,
  packSelectionToSubgraph,
  pasteGraphClipboard,
  rectsIntersect,
  resolveNodeInputs,
  resolveNodeOutputs,
  screenToWorld,
  setSelectionNodeState,
  snapPoint,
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

export interface WireDragState {
  readonly side: 'from_output' | 'from_input';
  readonly nodeId: string;
  readonly portId: string;
  readonly typeId: string;
  readonly startWorld: CanvasPoint;
  readonly cursorWorld: CanvasPoint;
}

export class CanvasControl {
  viewport = $state<CanvasViewport>(INITIAL_VIEWPORT);
  selectedNodes = $state<ReadonlySet<string>>(new Set());
  selectedGroups = $state<ReadonlySet<string>>(new Set());
  selectedEdges = $state<ReadonlySet<string>>(new Set());
  snapToGrid = $state(true);
  renamingNodeId = $state<string | null>(null);
  wireDrag = $state<WireDragState | null>(null);
  marquee = $state<CanvasRect | null>(null);
  subgraphStack = $state<readonly string[]>([]);
  clipboard = $state.raw<GraphClipboard | null>(null);
  statusMessage = $state<string | null>(null);

  readonly history = new GraphHistory(50);

  #panStart: { readonly screen: CanvasPoint; readonly orig: CanvasViewport } | null = null;
  #dragMove: {
    readonly startWorld: CanvasPoint;
    readonly nodeOrigins: ReadonlyMap<string, CanvasPoint>;
    readonly groupOrigins: ReadonlyMap<string, CanvasPoint>;
    readonly snapshotPushed: boolean;
  } | null = null;
  #marqueeStart: CanvasPoint | null = null;

  get primaryNodeId(): string | null {
    return this.selectedNodes.size === 1 ? ([...this.selectedNodes][0] ?? null) : null;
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
    } else {
      this.selectedNodes = new Set([id]);
      this.selectedGroups = new Set();
      this.selectedEdges = new Set();
    }
  }

  selectGroup(id: string): void {
    this.selectedGroups = new Set([id]);
    this.selectedNodes = new Set();
    this.selectedEdges = new Set();
  }

  selectEdge(id: string): void {
    this.selectedEdges = new Set([id]);
    this.selectedNodes = new Set();
    this.selectedGroups = new Set();
  }

  fitToStage(graph: WorkflowGraph, width: number, height: number): void {
    this.viewport = fitGraphToViewport(graph.nodes, graph.groups, width, height);
  }

  zoomStep(factor: number, width: number, height: number): void {
    this.viewport = zoomViewportAt(this.viewport, { x: width / 2, y: height / 2 }, factor);
  }

  onWheel(event: WheelEvent, hostRect: DOMRect): void {
    event.preventDefault();
    const anchor = { x: event.clientX - hostRect.left, y: event.clientY - hostRect.top };
    const factor = event.deltaY < 0 ? 1.1 : 1 / 1.1;
    this.viewport = zoomViewportAt(this.viewport, anchor, factor);
  }

  startPan(event: PointerEvent): void {
    this.#panStart = {
      screen: { x: event.clientX, y: event.clientY },
      orig: this.viewport,
    };
  }

  startMarquee(event: PointerEvent, hostRect: DOMRect): void {
    const world = screenToWorld({ x: event.clientX - hostRect.left, y: event.clientY - hostRect.top }, this.viewport);
    this.#marqueeStart = world;
    this.marquee = { x: world.x, y: world.y, width: 0, height: 0 };
  }

  startNodeDrag(event: PointerEvent, hostRect: DOMRect, graph: WorkflowGraph, nodeId: string, readOnly: boolean): void {
    if (readOnly) return;
    if (!this.selectedNodes.has(nodeId)) this.selectSingleNode(nodeId, event.shiftKey);
    const ids = new Set(this.selectedNodes);
    const nodeOrigins = new Map<string, CanvasPoint>();
    for (const n of graph.nodes) {
      if (ids.has(n.id) && !n.pinned) nodeOrigins.set(n.id, { x: n.ui.x, y: n.ui.y });
    }
    if (nodeOrigins.size === 0) return;
    const startWorld = screenToWorld(
      { x: event.clientX - hostRect.left, y: event.clientY - hostRect.top },
      this.viewport,
    );
    this.#dragMove = { startWorld, nodeOrigins, groupOrigins: new Map(), snapshotPushed: false };
  }

  startGroupDrag(
    event: PointerEvent,
    hostRect: DOMRect,
    graph: WorkflowGraph,
    groupId: string,
    readOnly: boolean,
  ): void {
    if (readOnly) return;
    const group = graph.groups.find((g) => g.id === groupId);
    if (group === undefined || group.pinned) return;
    this.selectGroup(groupId);
    const groupOrigins = new Map<string, CanvasPoint>([[groupId, { x: group.x, y: group.y }]]);
    const nodeOrigins = new Map<string, CanvasPoint>();
    for (const nid of nodesInsideGroup(group, graph.nodes)) {
      const n = graph.nodes.find((x) => x.id === nid);
      if (n !== undefined && !n.pinned) nodeOrigins.set(nid, { x: n.ui.x, y: n.ui.y });
    }
    const startWorld = screenToWorld(
      { x: event.clientX - hostRect.left, y: event.clientY - hostRect.top },
      this.viewport,
    );
    this.#dragMove = { startWorld, nodeOrigins, groupOrigins, snapshotPushed: false };
  }

  startWireDrag(
    side: 'from_output' | 'from_input',
    nodeId: string,
    portId: string,
    typeId: string,
    startWorld: CanvasPoint,
  ): void {
    this.wireDrag = { side, nodeId, portId, typeId, startWorld, cursorWorld: startWorld };
  }

  onPointerMove(
    event: PointerEvent,
    hostRect: DOMRect,
    graph: WorkflowGraph,
    onChange: (next: WorkflowGraph) => void,
  ): void {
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
    if (this.#dragMove !== null) {
      if (!this.#dragMove.snapshotPushed) {
        this.history.push(graph);
        this.#dragMove = { ...this.#dragMove, snapshotPushed: true };
      }
      const dx = world.x - this.#dragMove.startWorld.x;
      const dy = world.y - this.#dragMove.startWorld.y;
      const { nodeOrigins, groupOrigins } = this.#dragMove;
      onChange({
        ...graph,
        nodes: graph.nodes.map((n) => {
          const orig = nodeOrigins.get(n.id);
          if (orig === undefined) return n;
          const pos = snapPoint({ x: orig.x + dx, y: orig.y + dy }, this.snapToGrid);
          return { ...n, ui: { ...n.ui, x: pos.x, y: pos.y } };
        }),
        groups: graph.groups.map((g) => {
          const orig = groupOrigins.get(g.id);
          if (orig === undefined) return g;
          const pos = snapPoint({ x: orig.x + dx, y: orig.y + dy }, this.snapToGrid);
          return { ...g, x: pos.x, y: pos.y };
        }),
      });
    }
  }

  onPointerUp(
    graph: WorkflowGraph,
    catalog: WorkflowCatalogSnapshot | null,
    onDropEmptyWire?: (drag: WireDragState) => void,
  ): void {
    this.#panStart = null;
    this.#dragMove = null;
    if (this.#marqueeStart !== null && this.marquee !== null) {
      const rect = this.marquee;
      const hit = new Set<string>();
      for (const n of graph.nodes) {
        const ins = resolveNodeInputs(n, catalog).length;
        const outs = resolveNodeOutputs(n, catalog).length;
        if (rectsIntersect(rect, nodeBounds(n, ins, outs))) hit.add(n.id);
      }
      this.selectedNodes = hit;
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
    onChange: (next: WorkflowGraph) => void,
  ): void {
    const drag = this.wireDrag;
    this.wireDrag = null;
    if (drag === null) return;
    const res =
      drag.side === 'from_output' && targetSide === 'input'
        ? connectGraphPorts(graph, drag.nodeId, drag.portId, targetNodeId, targetPortId, catalog)
        : drag.side === 'from_input' && targetSide === 'output'
          ? connectGraphPorts(graph, targetNodeId, targetPortId, drag.nodeId, drag.portId, catalog)
          : { graph, error: 'Connect an output port to an input port' };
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
    onChange: (next: WorkflowGraph) => void,
  ): GraphNode {
    this.history.push(graph);
    const pos = snapPoint(worldPos, this.snapToGrid);
    const node = createNodeFromDescriptor(desc, pos.x, pos.y, new Set(graph.nodes.map((n) => n.id)));
    onChange({ ...graph, nodes: [...graph.nodes, node] });
    this.selectSingleNode(node.id, false);
    return node;
  }

  deleteSelection(graph: WorkflowGraph, onChange: (next: WorkflowGraph) => void): void {
    if (!this.hasSelection) return;
    this.history.push(graph);
    onChange(deleteSelectionFromGraph(graph, this.selectedNodes, this.selectedGroups, this.selectedEdges));
    this.clearSelection();
  }

  applyState(graph: WorkflowGraph, state: NodeState, onChange: (next: WorkflowGraph) => void): void {
    if (this.selectedNodes.size === 0 && this.selectedGroups.size === 0) return;
    this.history.push(graph);
    onChange(setSelectionNodeState(graph, this.selectedNodes, this.selectedGroups, state));
  }

  applyColor(graph: WorkflowGraph, color: string | null, onChange: (next: WorkflowGraph) => void): void {
    this.history.push(graph);
    onChange({
      ...graph,
      nodes: graph.nodes.map((n) => (this.selectedNodes.has(n.id) ? { ...n, color } : n)),
      groups: graph.groups.map((g) => (this.selectedGroups.has(g.id) ? { ...g, color } : g)),
    });
  }

  togglePin(graph: WorkflowGraph, onChange: (next: WorkflowGraph) => void): void {
    this.history.push(graph);
    onChange({
      ...graph,
      nodes: graph.nodes.map((n) => (this.selectedNodes.has(n.id) ? { ...n, pinned: !n.pinned } : n)),
      groups: graph.groups.map((g) => (this.selectedGroups.has(g.id) ? { ...g, pinned: !g.pinned } : g)),
    });
  }

  groupSelection(graph: WorkflowGraph, onChange: (next: WorkflowGraph) => void): void {
    const res = groupSelectionIntoContainer(graph, this.selectedNodes);
    if (res.groupId === null) return;
    this.history.push(graph);
    onChange(res.graph);
    this.selectGroup(res.groupId);
  }

  packSubgraph(
    graph: WorkflowGraph,
    catalog: WorkflowCatalogSnapshot | null,
    onChange: (next: WorkflowGraph) => void,
  ): void {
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

  unpackSelectedSubgraph(graph: WorkflowGraph, onChange: (next: WorkflowGraph) => void): void {
    const id = this.primaryNodeId;
    if (id === null) return;
    this.history.push(graph);
    onChange(unpackSubgraphNode(graph, id));
    this.clearSelection();
  }

  copySelection(graph: WorkflowGraph): void {
    if (this.selectedNodes.size === 0) return;
    this.clipboard = copyGraphSelection(graph, this.selectedNodes);
  }

  pasteSelection(graph: WorkflowGraph, onChange: (next: WorkflowGraph) => void): void {
    if (this.clipboard === null) return;
    this.history.push(graph);
    const res = pasteGraphClipboard(graph, this.clipboard, 40);
    onChange(res.graph);
    this.selectedNodes = new Set(res.pastedIds);
  }

  undo(graph: WorkflowGraph, onChange: (next: WorkflowGraph) => void): void {
    const prev = this.history.undo(graph);
    if (prev !== null) onChange(prev);
  }

  redo(graph: WorkflowGraph, onChange: (next: WorkflowGraph) => void): void {
    const next = this.history.redo(graph);
    if (next !== null) onChange(next);
  }
}
