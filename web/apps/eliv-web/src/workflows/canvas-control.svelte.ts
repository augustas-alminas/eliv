/* oxlint-disable prefer-readonly-parameter-types -- workflow canvas controller bridging veil-graph */
import { GraphCanvasControl, screenToWorld, type GraphPoint, type GraphTone, type GraphWireDraft } from 'veil-graph';
import {
  autoLayoutWorkflowGraph,
  connectGraphPorts,
  copyGraphSelection,
  deleteSelectionFromGraph,
  GraphHistory,
  groupSelectionIntoContainer,
  insertPresetIntoGraph,
  packSelectionToSubgraph,
  pasteGraphClipboard,
  setSelectionNodeState,
  unpackSubgraphNode,
  type GraphClipboard,
  type GraphNode,
  type NodeDescriptor,
  type NodeState,
  type WorkflowCatalogSnapshot,
  type WorkflowGraph,
  type WorkflowPresetRecord,
} from '$core';
import {
  appendDynamicBranchInGraph,
  applyMovedPositions,
  applyResizedEntity,
  applyToneToSelection,
  buildAddedNodeGraph,
  patchNodeConfigInGraph,
  togglePinOnSelection,
} from './canvas-mutations';

type GraphSink = (next: WorkflowGraph) => void;

export class CanvasControl {
  readonly view = new GraphCanvasControl();
  readonly history = new GraphHistory(50);
  subgraphStack = $state<readonly string[]>([]);
  clipboard = $state.raw<GraphClipboard | null>(null);
  statusMessage = $state<string | null>(null);

  get primaryNodeId(): string | null {
    return this.view.primaryNodeId;
  }

  get primaryGroupId(): string | null {
    return this.view.primaryGroupId;
  }

  get hasSelection(): boolean {
    return this.view.hasSelection;
  }

  clearSelection(): void {
    this.view.clearSelection();
  }

  selectSingleNode(id: string, additive: boolean): void {
    this.view.selectNode(id, additive);
  }

  viewportSpawnPoint(graph: WorkflowGraph): GraphPoint {
    const center = screenToWorld({ x: this.view.stageWidth / 2, y: this.view.stageHeight / 2 }, this.view.viewport);
    let x = Math.round(center.x / 20) * 20;
    let y = Math.round(center.y / 20) * 20;
    for (let i = 0; i < 8; i += 1) {
      const cx = x;
      const cy = y;
      if (!graph.nodes.some((n) => Math.abs(n.ui.x - cx) < 28 && Math.abs(n.ui.y - cy) < 28)) break;
      x += 32;
      y += 28;
    }
    return { x, y };
  }

  #commit(graph: WorkflowGraph, next: WorkflowGraph, onChange: GraphSink): void {
    this.history.push(graph);
    this.statusMessage = null;
    onChange(next);
  }

  addNode(
    graph: WorkflowGraph,
    desc: NodeDescriptor,
    worldPos: GraphPoint,
    onChange: GraphSink,
    pendingWire: GraphWireDraft | null = null,
    catalog: WorkflowCatalogSnapshot | null = null,
  ): GraphNode {
    const added = buildAddedNodeGraph(graph, desc, worldPos, this.view.snapToGrid, pendingWire, catalog);
    this.#commit(graph, added.graph, onChange);
    return added.node;
  }

  moveEntities(
    graph: WorkflowGraph,
    nodePositions: ReadonlyMap<string, GraphPoint>,
    groupPositions: ReadonlyMap<string, GraphPoint>,
    firstFrame: boolean,
    onChange: GraphSink,
  ): void {
    if (firstFrame) this.history.push(graph);
    onChange(applyMovedPositions(graph, nodePositions, groupPositions));
  }

  resizeEntity(
    graph: WorkflowGraph,
    kind: 'node' | 'group',
    id: string,
    width: number,
    height: number,
    firstFrame: boolean,
    onChange: GraphSink,
  ): void {
    if (firstFrame) this.history.push(graph);
    onChange(applyResizedEntity(graph, kind, id, width, height));
  }

  connectPorts(
    graph: WorkflowGraph,
    fromNodeId: string,
    fromPortId: string,
    toNodeId: string,
    toPortId: string,
    catalog: WorkflowCatalogSnapshot | null,
    onChange: GraphSink,
  ): void {
    const res = connectGraphPorts(graph, fromNodeId, fromPortId, toNodeId, toPortId, catalog);
    if (res.error !== null) {
      this.statusMessage = res.error;
      return;
    }
    this.#commit(graph, res.graph, onChange);
  }

  disconnectEdge(graph: WorkflowGraph, edgeId: string, onChange: GraphSink): void {
    this.#commit(graph, { ...graph, edges: graph.edges.filter((e) => e.id !== edgeId) }, onChange);
    this.view.clearSelection();
  }

  deleteSelection(graph: WorkflowGraph, onChange: GraphSink): void {
    if (!this.view.hasSelection) return;
    const next = deleteSelectionFromGraph(
      graph,
      this.view.selectedNodes,
      this.view.selectedGroups,
      this.view.selectedEdges,
    );
    this.#commit(graph, next, onChange);
    this.view.clearSelection();
  }

  setSelectionState(graph: WorkflowGraph, state: NodeState, onChange: GraphSink): void {
    if (this.view.selectedNodes.size === 0 && this.view.selectedGroups.size === 0) return;
    this.#commit(
      graph,
      setSelectionNodeState(graph, this.view.selectedNodes, this.view.selectedGroups, state),
      onChange,
    );
  }

  setSelectionTone(graph: WorkflowGraph, tone: GraphTone, onChange: GraphSink): void {
    if (this.view.selectedNodes.size === 0 && this.view.selectedGroups.size === 0) return;
    this.#commit(graph, applyToneToSelection(graph, this.view.selectedNodes, this.view.selectedGroups, tone), onChange);
  }

  toggleSelectionPin(graph: WorkflowGraph, onChange: GraphSink): void {
    if (this.view.selectedNodes.size === 0 && this.view.selectedGroups.size === 0) return;
    this.#commit(graph, togglePinOnSelection(graph, this.view.selectedNodes, this.view.selectedGroups), onChange);
  }

  toggleNodeCollapsed(graph: WorkflowGraph, nodeId: string, onChange: GraphSink): void {
    this.#commit(
      graph,
      { ...graph, nodes: graph.nodes.map((n) => (n.id === nodeId ? { ...n, collapsed: !n.collapsed } : n)) },
      onChange,
    );
  }

  renameNode(graph: WorkflowGraph, nodeId: string, title: string, onChange: GraphSink): void {
    const clean = title.trim();
    this.view.renamingNodeId = null;
    if (clean === '') return;
    const prev = graph.nodes.find((n) => n.id === nodeId);
    if (prev === undefined || prev.label === clean) return;
    this.#commit(
      graph,
      { ...graph, nodes: graph.nodes.map((n) => (n.id === nodeId ? { ...n, label: clean } : n)) },
      onChange,
    );
  }

  updateNodeConfig(graph: WorkflowGraph, nodeId: string, key: string, value: unknown, onChange: GraphSink): void {
    this.#commit(graph, patchNodeConfigInGraph(graph, nodeId, key, value), onChange);
  }

  addDynamicBranch(graph: WorkflowGraph, nodeId: string, onChange: GraphSink): void {
    const next = appendDynamicBranchInGraph(graph, nodeId);
    if (next !== null) this.#commit(graph, next, onChange);
  }

  groupSelection(graph: WorkflowGraph, onChange: GraphSink): void {
    if (this.view.selectedNodes.size === 0) return;
    const res = groupSelectionIntoContainer(graph, this.view.selectedNodes);
    if (res.groupId === null) return;
    this.#commit(graph, res.graph, onChange);
    this.view.selectGroup(res.groupId);
  }

  packSelection(graph: WorkflowGraph, catalog: WorkflowCatalogSnapshot | null, onChange: GraphSink): void {
    if (this.view.selectedNodes.size < 2) {
      this.statusMessage = 'Select at least 2 nodes to pack into a subgraph';
      return;
    }
    const res = packSelectionToSubgraph(graph, this.view.selectedNodes, catalog);
    if (res.subgraphNodeId === null) return;
    this.#commit(graph, res.graph, onChange);
    this.view.selectNode(res.subgraphNodeId, false);
  }

  unpackSelectedSubgraph(graph: WorkflowGraph, onChange: GraphSink): void {
    const id = this.view.primaryNodeId;
    if (id === null) return;
    const next = unpackSubgraphNode(graph, id);
    if (next !== graph) {
      this.#commit(graph, next, onChange);
      this.view.clearSelection();
    }
  }

  copySelection(graph: WorkflowGraph): void {
    if (this.view.selectedNodes.size === 0) return;
    this.clipboard = copyGraphSelection(graph, this.view.selectedNodes);
  }

  pasteSelection(graph: WorkflowGraph, onChange: GraphSink): void {
    if (this.clipboard === null) return;
    const res = pasteGraphClipboard(graph, this.clipboard, 40);
    this.#commit(graph, res.graph, onChange);
    this.view.clearSelection();
    this.view.selectedNodes = new Set(res.pastedIds);
  }

  duplicateSelection(graph: WorkflowGraph, onChange: GraphSink): void {
    if (this.view.selectedNodes.size === 0) return;
    const clip = copyGraphSelection(graph, this.view.selectedNodes);
    const res = pasteGraphClipboard(graph, clip, 40);
    this.#commit(graph, res.graph, onChange);
    this.view.clearSelection();
    this.view.selectedNodes = new Set(res.pastedIds);
  }

  autoLayout(
    graph: WorkflowGraph,
    catalog: WorkflowCatalogSnapshot | null,
    onChange: GraphSink,
    selectionOnly = false,
  ): void {
    const onlyNodeIds = selectionOnly && this.view.selectedNodes.size > 0 ? this.view.selectedNodes : undefined;
    const next = autoLayoutWorkflowGraph(graph, catalog, {
      ...(onlyNodeIds === undefined ? {} : { onlyNodeIds }),
      snap: this.view.snapToGrid,
    });
    if (next !== graph) {
      this.#commit(graph, next, onChange);
    }
  }

  insertPreset(
    graph: WorkflowGraph,
    preset: WorkflowPresetRecord,
    worldPos: GraphPoint,
    onChange: GraphSink,
  ): readonly string[] {
    const res = insertPresetIntoGraph(graph, preset, worldPos, this.view.snapToGrid);
    this.#commit(graph, res.graph, onChange);
    this.view.clearSelection();
    this.view.selectedNodes = new Set(res.insertedNodeIds);
    return res.insertedNodeIds;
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
