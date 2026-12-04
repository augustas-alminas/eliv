import type { GraphEdge, GraphNode, NodeGroup, WorkflowGraph } from './workflow-types';

export type GraphDiffKind = 'added' | 'removed' | 'changed';

export interface GraphDiffEntry {
  readonly id: string;
  readonly kind: GraphDiffKind;
  readonly category: 'template' | 'node' | 'wire' | 'group';
  readonly title: string;
  readonly detail: string | null;
}

export interface WorkflowGraphDiff {
  readonly entries: readonly GraphDiffEntry[];
  readonly total: number;
  readonly summary: string;
}

function stableJson(value: unknown): string {
  if (value === null || typeof value !== 'object') return JSON.stringify(value);
  if (Array.isArray(value)) return `[${value.map((item) => stableJson(item)).join(',')}]`;
  const entries: { readonly k: string; readonly v: unknown }[] = [];
  for (const [k, v] of Object.entries(value)) entries.push({ k, v });
  entries.sort((a, b) => a.k.localeCompare(b.k));
  return `{${entries.map((e) => `${JSON.stringify(e.k)}:${stableJson(e.v)}`).join(',')}}`;
}

function describeNodeChanges(before: GraphNode, after: GraphNode): readonly string[] {
  const parts: string[] = [];
  if (before.label !== after.label) parts.push(`renamed from "${before.label}"`);
  if (before.state !== after.state) parts.push(`state → ${after.state}`);
  if (before.pinned !== after.pinned) parts.push(after.pinned ? 'pinned' : 'unpinned');
  if (before.collapsed !== after.collapsed) parts.push(after.collapsed ? 'collapsed' : 'expanded');
  if ((before.color ?? null) !== (after.color ?? null)) parts.push('color');
  if (stableJson(before.config) !== stableJson(after.config)) parts.push('parameters');
  if (stableJson(before.subgraph ?? null) !== stableJson(after.subgraph ?? null)) parts.push('subgraph');
  if (
    before.ui.x !== after.ui.x ||
    before.ui.y !== after.ui.y ||
    (before.ui.width ?? null) !== (after.ui.width ?? null)
  ) {
    parts.push('layout');
  }
  return parts;
}

function edgeKey(edge: GraphEdge): string {
  return `${edge.from}:${edge.from_port}->${edge.to}:${edge.to_port}:${edge.kind}`;
}

function formatEdgeLabel(edge: GraphEdge, labels: Readonly<Record<string, string>>): string {
  const from = labels[edge.from] ?? edge.from;
  const to = labels[edge.to] ?? edge.to;
  return `${from}.${edge.from_port} → ${to}.${edge.to_port}`;
}

function diffNodes(before: WorkflowGraph, after: WorkflowGraph): readonly GraphDiffEntry[] {
  const out: GraphDiffEntry[] = [];
  const beforeMap = new Map(before.nodes.map((n) => [n.id, n]));
  const afterMap = new Map(after.nodes.map((n) => [n.id, n]));
  for (const node of after.nodes) {
    const prev = beforeMap.get(node.id);
    if (prev === undefined) {
      out.push({ id: `node+:${node.id}`, kind: 'added', category: 'node', title: node.label, detail: node.kind });
    } else {
      const changes = describeNodeChanges(prev, node);
      if (changes.length > 0) {
        out.push({
          id: `node~:${node.id}`,
          kind: 'changed',
          category: 'node',
          title: node.label,
          detail: changes.join(', '),
        });
      }
    }
  }
  for (const node of before.nodes) {
    if (!afterMap.has(node.id)) {
      out.push({ id: `node-:${node.id}`, kind: 'removed', category: 'node', title: node.label, detail: node.kind });
    }
  }
  return out;
}

function diffEdges(before: WorkflowGraph, after: WorkflowGraph): readonly GraphDiffEntry[] {
  const out: GraphDiffEntry[] = [];
  const labels: Record<string, string> = {};
  for (const n of before.nodes) labels[n.id] = n.label;
  for (const n of after.nodes) labels[n.id] = n.label;
  const beforeKeys = new Map(before.edges.map((e) => [edgeKey(e), e]));
  const afterKeys = new Map(after.edges.map((e) => [edgeKey(e), e]));
  for (const [key, edge] of afterKeys) {
    if (!beforeKeys.has(key)) {
      out.push({
        id: `edge+:${key}`,
        kind: 'added',
        category: 'wire',
        title: formatEdgeLabel(edge, labels),
        detail: null,
      });
    }
  }
  for (const [key, edge] of beforeKeys) {
    if (!afterKeys.has(key)) {
      out.push({
        id: `edge-:${key}`,
        kind: 'removed',
        category: 'wire',
        title: formatEdgeLabel(edge, labels),
        detail: null,
      });
    }
  }
  return out;
}

function diffGroups(before: readonly NodeGroup[], after: readonly NodeGroup[]): readonly GraphDiffEntry[] {
  const out: GraphDiffEntry[] = [];
  const beforeMap = new Map(before.map((g) => [g.id, g]));
  const afterMap = new Map(after.map((g) => [g.id, g]));
  for (const grp of after) {
    const prev = beforeMap.get(grp.id);
    if (prev === undefined) {
      out.push({ id: `grp+:${grp.id}`, kind: 'added', category: 'group', title: grp.title, detail: 'container' });
    } else if (stableJson(prev) !== stableJson(grp)) {
      out.push({
        id: `grp~:${grp.id}`,
        kind: 'changed',
        category: 'group',
        title: grp.title,
        detail: 'container updated',
      });
    }
  }
  for (const grp of before) {
    if (!afterMap.has(grp.id)) {
      out.push({ id: `grp-:${grp.id}`, kind: 'removed', category: 'group', title: grp.title, detail: 'container' });
    }
  }
  return out;
}

/** Computes a human-readable summary of unsaved changes between the saved and current workflow graphs. */
export function diffWorkflowGraphs(saved: WorkflowGraph | null, current: WorkflowGraph | null): WorkflowGraphDiff {
  if (saved === null || current === null) {
    return { entries: [], total: 0, summary: 'No changes' };
  }
  const entries: GraphDiffEntry[] = [];
  if (saved.name !== current.name) {
    entries.push({
      id: 'tpl:name',
      kind: 'changed',
      category: 'template',
      title: `Renamed to "${current.name}"`,
      detail: `was "${saved.name}"`,
    });
  }
  if (saved.description !== current.description) {
    entries.push({
      id: 'tpl:desc',
      kind: 'changed',
      category: 'template',
      title: 'Description updated',
      detail: null,
    });
  }
  entries.push(...diffNodes(saved, current), ...diffEdges(saved, current), ...diffGroups(saved.groups, current.groups));
  const total = entries.length;
  const summary = total === 0 ? 'No changes' : `${String(total)} ${total === 1 ? 'change' : 'changes'}`;
  return { entries, total, summary };
}
