/* oxlint-disable prefer-readonly-parameter-types -- Studio template editing & validation controller */
import type { Toaster } from 'veil-ui';
import {
  cloneGraph,
  parseGraphJson,
  type GraphNode,
  type ValidationIssue,
  type WorkbenchStore,
  type WorkflowGraph,
} from '$core';
import { CanvasControl, type WireDragState } from './canvas-control.svelte';

export class StudioControl {
  readonly canvas = new CanvasControl();
  graph = $state<WorkflowGraph | null>(null);
  loadedTemplateId = $state<string | null>(null);
  dirty = $state(false);
  saving = $state(false);
  running = $state(false);
  inspectorOpen = $state(false);
  browserOpen = $state(false);
  pendingWire = $state<WireDragState | null>(null);
  importOpen = $state(false);
  importText = $state('');
  issues = $state.raw<readonly ValidationIssue[]>([]);

  loadTemplate(store: WorkbenchStore, templateId: string | null): void {
    const tpl =
      templateId === null
        ? store.workflows.templates[0]
        : (store.workflows.templates.find((t) => t.id === templateId) ?? store.workflows.templates[0]);
    if (tpl === undefined) {
      this.graph = null;
      this.loadedTemplateId = null;
      return;
    }
    if (this.loadedTemplateId === tpl.id && this.graph !== null) return;
    this.loadedTemplateId = tpl.id;
    this.graph = parseGraphJson(tpl.graph_json);
    this.dirty = false;
    this.issues = [];
    this.canvas.clearSelection();
    this.canvas.subgraphStack = [];
    this.canvas.history.clear();
  }

  /** Returns the active editable graph (root graph or currently entered inline subgraph). */
  get activeGraph(): WorkflowGraph | null {
    if (this.graph === null) return null;
    let cur: WorkflowGraph = this.graph;
    for (const subId of this.canvas.subgraphStack) {
      const subNode = cur.nodes.find((n) => n.id === subId && n.subgraph !== undefined && n.subgraph !== null);
      if (subNode?.subgraph === undefined || subNode.subgraph === null) break;
      cur = {
        schema_version: cur.schema_version,
        id: subNode.id,
        name: subNode.label,
        description: '',
        groups: subNode.subgraph.groups,
        nodes: subNode.subgraph.nodes,
        edges: subNode.subgraph.edges,
      };
    }
    return cur;
  }

  updateActiveGraph(next: WorkflowGraph): void {
    if (this.graph === null) return;
    if (this.canvas.subgraphStack.length === 0) {
      this.graph = next;
    } else {
      this.graph = this.#patchSubgraphAt(this.graph, this.canvas.subgraphStack, next);
    }
    this.dirty = true;
  }

  #patchSubgraphAt(root: WorkflowGraph, stack: readonly string[], replacement: WorkflowGraph): WorkflowGraph {
    const [head, ...rest] = stack;
    if (head === undefined) return replacement;
    return {
      ...root,
      nodes: root.nodes.map((n) => {
        if (n.id !== head || n.subgraph === undefined || n.subgraph === null) return n;
        if (rest.length === 0) {
          return {
            ...n,
            subgraph: {
              ...n.subgraph,
              groups: replacement.groups,
              nodes: replacement.nodes,
              edges: replacement.edges,
            },
          };
        }
        const nested = this.#patchSubgraphAt(
          {
            schema_version: root.schema_version,
            id: n.id,
            name: n.label,
            description: '',
            groups: n.subgraph.groups,
            nodes: n.subgraph.nodes,
            edges: n.subgraph.edges,
          },
          rest,
          replacement,
        );
        return {
          ...n,
          subgraph: { ...n.subgraph, groups: nested.groups, nodes: nested.nodes, edges: nested.edges },
        };
      }),
    };
  }

  updateSelectedNode(patch: Partial<GraphNode>): void {
    const cur = this.activeGraph;
    const id = this.canvas.primaryNodeId;
    if (cur === null || id === null) return;
    this.canvas.history.push(cur);
    const nextNodes: GraphNode[] = [];
    for (const n of cur.nodes) {
      nextNodes.push(n.id === id ? { ...n, ...patch } : n);
    }
    this.updateActiveGraph({ ...cur, nodes: nextNodes });
  }

  async validate(store: WorkbenchStore, toaster: Toaster): Promise<boolean> {
    if (this.graph === null) return false;
    try {
      const res = await store.workflows.api.validateGraph(this.graph);
      this.issues = res.issues;
      if (res.valid) toaster.show('Workflow graph is valid');
      else toaster.show(`${String(res.issues.length)} validation issue(s)`);
      return res.valid;
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Validation failed');
      return false;
    }
  }

  async save(store: WorkbenchStore, toaster: Toaster): Promise<void> {
    if (this.graph === null || this.loadedTemplateId === null) return;
    this.saving = true;
    try {
      const updated = await store.workflows.api.updateTemplate(this.loadedTemplateId, {
        name: this.graph.name,
        description: this.graph.description,
        graph: this.graph,
      });
      this.dirty = false;
      this.issues = [];
      await store.workflows.ensureLoaded(true);
      this.loadedTemplateId = updated.id;
      toaster.show(`Saved ${updated.name}`);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Save failed');
    } finally {
      this.saving = false;
    }
  }

  async createBlank(store: WorkbenchStore, toaster: Toaster): Promise<void> {
    const name = `Workflow ${String(store.workflows.templates.length + 1)}`;
    const graph: WorkflowGraph = {
      schema_version: 1,
      id: `wf-${String(Date.now())}`,
      name,
      description: 'Custom workflow template',
      groups: [],
      nodes: [
        {
          id: 'trig_1',
          kind: 'trigger.action',
          label: 'Action Input',
          config: { prompt_label: 'Describe task…', agent_callable: false },
          state: 'normal',
          pinned: false,
          collapsed: false,
          ui: { x: 80, y: 160 },
        },
      ],
      edges: [],
    };
    try {
      const created = await store.workflows.api.createTemplate({ name, description: graph.description, graph });
      await store.workflows.ensureLoaded(true);
      store.workflows.selectedTemplateId = created.id;
      this.loadedTemplateId = null;
      this.loadTemplate(store, created.id);
      toaster.show(`Created ${created.name}`);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Create failed');
    }
  }

  async dryRun(store: WorkbenchStore, toaster: Toaster): Promise<void> {
    if (this.loadedTemplateId === null) return;
    if (this.dirty) await this.save(store, toaster);
    this.running = true;
    try {
      const run = await store.workflows.api.startRun({
        template_id: this.loadedTemplateId,
        project_id: store.projects[0]?.id ?? null,
        dry_run: true,
        trigger_summary: `Dry run: ${this.graph?.name ?? 'Template'}`,
        trigger_payload: { notes: 'Dry-run simulation' },
      });
      await store.workflows.loadRunDetail(run.id);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Dry run failed');
    } finally {
      this.running = false;
    }
  }

  exportJson(toaster: Toaster): void {
    if (this.graph === null) return;
    const text = JSON.stringify(cloneGraph(this.graph), null, 2);
    void navigator.clipboard?.writeText(text).then(
      () => toaster.show('Copied workflow JSON to clipboard'),
      () => toaster.show('Could not access clipboard'),
    );
  }

  async importJson(store: WorkbenchStore, toaster: Toaster): Promise<void> {
    const parsed = parseGraphJson(this.importText);
    if (parsed === null) {
      toaster.show('Invalid workflow JSON');
      return;
    }
    try {
      const created = await store.workflows.api.createTemplate({
        name: parsed.name || 'Imported workflow',
        description: parsed.description,
        graph: parsed,
      });
      await store.workflows.ensureLoaded(true);
      store.workflows.selectedTemplateId = created.id;
      this.loadedTemplateId = null;
      this.loadTemplate(store, created.id);
      this.importOpen = false;
      this.importText = '';
      toaster.show(`Imported ${created.name}`);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Import failed');
    }
  }
}
