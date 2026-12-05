import { describe, expect, it } from 'vitest';
import {
  autoLayoutWorkflowGraph,
  extractPresetPayload,
  insertPresetIntoGraph,
  workflowGraphToVeilGraph,
  type GraphNode,
  type WorkflowCatalogSnapshot,
  type WorkflowGraph,
  type WorkflowRunStepRecord,
} from '$core';

const CATALOG: WorkflowCatalogSnapshot = {
  schema_version: 1,
  types: [{ id: 'flow', label: 'Flow', kind: 'primitive', socket_shape: 'diamond' }],
  nodes: [
    {
      kind: 'trigger.action',
      category: 'Triggers',
      label: 'Action',
      description: '',
      doc_bullets: [],
      side_effect_level: 'pure',
      dynamic_outputs: 'none',
      inputs: [],
      outputs: [{ id: 'out', label: 'Out', type_id: 'flow', doc: '' }],
    },
    {
      kind: 'agent',
      category: 'Agents',
      label: 'Agent',
      description: '',
      doc_bullets: [],
      side_effect_level: 'read_only',
      dynamic_outputs: 'agent_exit_ports',
      inputs: [
        { id: 'entry', label: 'Entry', type_id: 'flow', mode: 'wire_only', doc: '', multi: true, required: true },
        { id: 'tools', label: 'Tools', type_id: 'tool', mode: 'wire_only', doc: '', multi: true, required: false },
      ],
      outputs: [{ id: 'done', label: 'Done', type_id: 'flow', doc: '' }],
    },
    {
      kind: 'git.read',
      role: 'tool',
      category: 'Capabilities',
      label: 'Git Read',
      description: '',
      doc_bullets: [],
      side_effect_level: 'read_only',
      dynamic_outputs: 'none',
      inputs: [],
      outputs: [{ id: 'tool', label: 'Tool', type_id: 'tool', doc: '' }],
    },
  ],
};

function makeNode(id: string, kind: string, x: number, y: number, pinned = false): GraphNode {
  return { id, kind, label: id, state: 'normal', color: null, collapsed: false, pinned, config: {}, ui: { x, y } };
}

function makeStep(
  nodeId: string,
  status: WorkflowRunStepRecord['status'],
  selectedPorts: readonly string[],
): WorkflowRunStepRecord {
  return {
    id: status === 'succeeded' ? 1 : 2,
    run_id: 'r1',
    node_id: nodeId,
    node_kind: 'agent',
    attempt: 1,
    status,
    selected_ports: selectedPorts,
    input: null,
    output: status === 'succeeded' ? {} : null,
    trace: null,
    session_id: null,
    turns_used: 0,
    input_tokens: 0,
    output_tokens: 0,
    est_cost_cents: 0,
    error_message: null,
    started_at: 1,
    finished_at: status === 'running' ? null : 2,
  };
}

function baseGraph(): WorkflowGraph {
  return {
    schema_version: 1,
    id: 'g-layout',
    name: 'Layout Test',
    description: '',
    groups: [],
    nodes: [
      makeNode('t1', 'trigger.action', 900, 400),
      makeNode('a1', 'agent', 100, 80),
      makeNode('a2', 'agent', 1200, 600, true),
    ],
    edges: [
      { id: 'e1', kind: 'flow', from: 't1', from_port: 'out', to: 'a1', to_port: 'entry' },
      { id: 'e2', kind: 'flow', from: 'a1', from_port: 'done', to: 'a2', to_port: 'entry' },
    ],
  };
}

describe('auto DAG layout', () => {
  it('orders pipeline left-to-right, tucks tools under target, and preserves pinned nodes', () => {
    const g = baseGraph();
    const messy: WorkflowGraph = {
      ...g,
      nodes: [...g.nodes, makeNode('tool1', 'git.read', 50, 900)],
      edges: [...g.edges, { id: 'e_tool', kind: 'tool', from: 'tool1', from_port: 'tool', to: 'a1', to_port: 'tools' }],
    };

    const tidy = autoLayoutWorkflowGraph(messy, CATALOG);
    const t1 = tidy.nodes.find((n) => n.id === 't1')!;
    const a1 = tidy.nodes.find((n) => n.id === 'a1')!;
    const a2 = tidy.nodes.find((n) => n.id === 'a2')!;
    const tool1 = tidy.nodes.find((n) => n.id === 'tool1')!;

    expect(t1.ui.x).toBeLessThan(a1.ui.x);
    expect(tool1.ui.x).toBe(a1.ui.x);
    expect(tool1.ui.y).toBeGreaterThan(a1.ui.y);
    expect(a2.ui).toEqual({ x: 1200, y: 600 });
  });
});

describe('node presets', () => {
  it('extracts normalized presets and inserts them with fresh remapped IDs', () => {
    const g0 = baseGraph();
    const payload = extractPresetPayload(g0, new Set(['a1', 'a2']));
    expect(payload).not.toBeNull();
    expect(payload?.nodes).toHaveLength(2);
    expect(payload?.edges).toHaveLength(1);
    expect(Math.min(...(payload?.nodes.map((n) => n.ui.x) ?? []))).toBe(0);

    const inserted = insertPresetIntoGraph(
      g0,
      {
        id: 'pre-1',
        name: 'Pair',
        description: '',
        nodes: payload!.nodes,
        edges: payload!.edges,
        created_at: 0,
        updated_at: 0,
      },
      { x: 400, y: 300 },
    );
    expect(inserted.insertedNodeIds).toHaveLength(2);
    expect(inserted.graph.nodes).toHaveLength(5);
    expect(inserted.graph.edges).toHaveLength(3);
    expect(inserted.insertedNodeIds.every((id) => id !== 'a1' && id !== 'a2')).toBe(true);
  });
});

describe('live edge pulse projection', () => {
  it('marks edges feeding a running step as pulsing and steady edges as non-pulsing', () => {
    const g0 = baseGraph();
    const steps = new Map<string, WorkflowRunStepRecord>([
      ['t1', makeStep('t1', 'succeeded', ['out'])],
      ['a1', makeStep('a1', 'running', [])],
    ]);
    const doc = workflowGraphToVeilGraph(g0, CATALOG, steps);
    expect(doc.edges.find((e) => e.id === 'e1')?.pulsing).toBe(true);
    expect(doc.edges.find((e) => e.id === 'e2')?.pulsing).toBe(true);

    const doneSteps = new Map<string, WorkflowRunStepRecord>([
      ['t1', makeStep('t1', 'succeeded', ['out'])],
      ['a1', makeStep('a1', 'succeeded', ['done'])],
    ]);
    const doneDoc = workflowGraphToVeilGraph(g0, CATALOG, doneSteps);
    expect(doneDoc.edges.find((e) => e.id === 'e1')?.pulsing).toBe(false);
  });
});
