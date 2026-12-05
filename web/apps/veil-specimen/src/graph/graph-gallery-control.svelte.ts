/* oxlint-disable prefer-readonly-parameter-types -- interactive specimen graph controller */
import {
  GraphCanvasControl,
  GraphHistory,
  type GraphDocument,
  type GraphNodeModel,
  type GraphNodeState,
  type GraphPoint,
  type GraphTone,
} from 'veil-graph';
import { applyTraceOverlay, createSpecimenGraph, type SpecimenNodeConfig } from '$core';

export class GraphGalleryControl {
  readonly canvas = new GraphCanvasControl();
  readonly history = new GraphHistory<GraphDocument>(40);

  doc = $state<GraphDocument>(createSpecimenGraph().doc);
  configs = $state<Readonly<Record<string, SpecimenNodeConfig>>>(createSpecimenGraph().configs);
  mode = $state<'edit' | 'trace'>('edit');
  leftPanel = $state<string | null>('nodes');
  leftWidth = $state(240);
  rightPanel = $state<string | null>('inspector');
  rightWidth = $state(280);
  #nextId = 1;

  readonly displayDoc = $derived(applyTraceOverlay(this.doc, this.mode === 'trace'));
  readonly selectedNode = $derived(
    this.canvas.primaryNodeId === null
      ? null
      : (this.doc.nodes.find((n) => n.id === this.canvas.primaryNodeId) ?? null),
  );

  resetSample(): void {
    const fresh = createSpecimenGraph();
    this.history.clear();
    this.doc = fresh.doc;
    this.configs = fresh.configs;
    this.canvas.clearSelection();
    requestAnimationFrame(() => {
      this.canvas.fitToStage(this.displayDoc);
    });
  }

  #commit(next: GraphDocument): void {
    this.history.push(this.doc);
    this.doc = next;
  }

  moveEntities(
    nodePositions: ReadonlyMap<string, GraphPoint>,
    groupPositions: ReadonlyMap<string, GraphPoint>,
    firstFrame: boolean,
  ): void {
    if (firstFrame) this.history.push(this.doc);
    this.doc = {
      ...this.doc,
      nodes: this.doc.nodes.map((n) => {
        const pt = nodePositions.get(n.id);
        return pt === undefined ? n : { ...n, x: pt.x, y: pt.y };
      }),
      groups: this.doc.groups.map((g) => {
        const pt = groupPositions.get(g.id);
        return pt === undefined ? g : { ...g, x: pt.x, y: pt.y };
      }),
    };
  }

  resizeEntity(kind: 'node' | 'group', id: string, width: number, height: number, firstFrame: boolean): void {
    if (firstFrame) this.history.push(this.doc);
    if (kind === 'node') {
      this.doc = { ...this.doc, nodes: this.doc.nodes.map((n) => (n.id === id ? { ...n, width } : n)) };
    } else {
      this.doc = { ...this.doc, groups: this.doc.groups.map((g) => (g.id === id ? { ...g, width, height } : g)) };
    }
  }

  connect(fromNodeId: string, fromPortId: string, toNodeId: string, toPortId: string): void {
    const exists = this.doc.edges.some(
      (e) => e.from === fromNodeId && e.fromPort === fromPortId && e.to === toNodeId && e.toPort === toPortId,
    );
    if (exists) return;
    const src = this.doc.nodes.find((n) => n.id === fromNodeId);
    const port = src?.outputs.find((p) => p.id === fromPortId);
    const kind = port?.kind === 'flow' ? 'flow' : port?.typeId === 'tool' ? 'dashed' : 'data';
    const id = `edge-${String(Date.now())}-${String(this.#nextId++)}`;
    this.#commit({
      ...this.doc,
      edges: [
        ...this.doc.edges,
        { id, from: fromNodeId, fromPort: fromPortId, to: toNodeId, toPort: toPortId, kind, tone: port?.tone },
      ],
    });
  }

  disconnectEdge(edgeId: string): void {
    this.#commit({ ...this.doc, edges: this.doc.edges.filter((e) => e.id !== edgeId) });
    this.canvas.clearSelection();
  }

  deleteSelection(): void {
    if (!this.canvas.hasSelection) return;
    const nodes = this.doc.nodes.filter((n) => !this.canvas.selectedNodes.has(n.id));
    const keptIds = new Set(nodes.map((n) => n.id));
    const edges = this.doc.edges.filter(
      (e) => !this.canvas.selectedEdges.has(e.id) && keptIds.has(e.from) && keptIds.has(e.to),
    );
    const groups = this.doc.groups.filter((g) => !this.canvas.selectedGroups.has(g.id));
    this.#commit({ nodes, edges, groups });
    this.canvas.clearSelection();
  }

  toggleCollapse(nodeId: string): void {
    this.doc = {
      ...this.doc,
      nodes: this.doc.nodes.map((n) => (n.id === nodeId ? { ...n, collapsed: n.collapsed !== true } : n)),
    };
  }

  renameNode(nodeId: string, title: string): void {
    const clean = title.trim();
    if (clean === '') return;
    this.#commit({
      ...this.doc,
      nodes: this.doc.nodes.map((n) => (n.id === nodeId ? { ...n, title: clean } : n)),
    });
  }

  setTone(tone: GraphTone): void {
    this.#commit({
      ...this.doc,
      nodes: this.doc.nodes.map((n) => (this.canvas.selectedNodes.has(n.id) ? { ...n, tone } : n)),
      groups: this.doc.groups.map((g) => (this.canvas.selectedGroups.has(g.id) ? { ...g, tone } : g)),
    });
  }

  setState(state: GraphNodeState): void {
    this.#commit({
      ...this.doc,
      nodes: this.doc.nodes.map((n) => (this.canvas.selectedNodes.has(n.id) ? { ...n, state } : n)),
      groups: this.doc.groups.map((g) => (this.canvas.selectedGroups.has(g.id) ? { ...g, state } : g)),
    });
  }

  togglePin(): void {
    this.#commit({
      ...this.doc,
      nodes: this.doc.nodes.map((n) => (this.canvas.selectedNodes.has(n.id) ? { ...n, pinned: n.pinned !== true } : n)),
    });
  }

  addSampleNode(kind: 'step' | 'tool', world?: GraphPoint): void {
    const id = `node-${String(this.#nextId++)}`;
    const pos = world ?? { x: 240 + this.#nextId * 24, y: 220 + this.#nextId * 18 };
    const node = buildSampleNode(id, kind, pos);
    this.#commit({ ...this.doc, nodes: [...this.doc.nodes, node] });
    this.configs = { ...this.configs, [id]: kind === 'step' ? { prompt: 'Summarize payload' } : { mode: 'read' } };
    this.canvas.selectNode(id, false);
  }

  patchConfig(nodeId: string, patch: Partial<SpecimenNodeConfig>): void {
    this.configs = { ...this.configs, [nodeId]: { ...this.configs[nodeId], ...patch } };
  }

  undo(): void {
    const prev = this.history.undo(this.doc);
    if (prev !== null) this.doc = prev;
  }

  redo(): void {
    const next = this.history.redo(this.doc);
    if (next !== null) this.doc = next;
  }
}

const SAMPLE_TOOL_OUTPUTS: GraphNodeModel['outputs'] = [
  {
    id: 'tool',
    label: 'Tool',
    side: 'output',
    kind: 'data',
    typeId: 'tool',
    typeLabel: 'Tool',
    tone: 'accent',
    shape: 'diamond',
  },
];

const SAMPLE_STEP_INPUTS: GraphNodeModel['inputs'] = [
  { id: 'in', label: 'Run', side: 'input', kind: 'flow', typeId: 'flow' },
  { id: 'data', label: 'Input', side: 'input', kind: 'data', typeId: 'json', typeLabel: 'JSON', tone: 'info' },
];

const SAMPLE_STEP_OUTPUTS: GraphNodeModel['outputs'] = [
  { id: 'out', label: 'Next', side: 'output', kind: 'flow', typeId: 'flow' },
  { id: 'text', label: 'Text', side: 'output', kind: 'data', typeId: 'text', typeLabel: 'Text', tone: 'info' },
];

function buildSampleNode(id: string, kind: 'step' | 'tool', pos: GraphPoint): GraphNodeModel {
  if (kind === 'tool') {
    return {
      id,
      title: 'Workspace files',
      badge: 'Tool',
      x: Math.round(pos.x),
      y: Math.round(pos.y),
      width: 240,
      inputs: [],
      outputs: SAMPLE_TOOL_OUTPUTS,
    };
  }
  return {
    id,
    title: 'Logic step',
    badge: 'Core',
    x: Math.round(pos.x),
    y: Math.round(pos.y),
    width: 248,
    inputs: SAMPLE_STEP_INPUTS,
    outputs: SAMPLE_STEP_OUTPUTS,
  };
}
