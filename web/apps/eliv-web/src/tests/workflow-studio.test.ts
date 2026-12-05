import { describe, expect, it } from 'vitest';
import {
  activeCatalogNodes,
  cubicBezierMidpointAngle,
  diffWorkflowGraphs,
  formatPortDisplayLabel,
  formatPortTypeLabel,
  groupCatalogNodes,
  groupCatalogNodesByArea,
  nodeSafetyPresentation,
  partitionPortsByFlow,
  splitInlineCode,
  STUDIO_SIDEBAR_DEFAULT_WIDTH,
  STUDIO_SIDEBAR_MAX_WIDTH,
  STUDIO_SIDEBAR_MIN_WIDTH,
  workflowGraphToVeilGraph,
  WorkflowsStore,
  type NodeDescriptor,
  type WorkflowCatalogSnapshot,
  type WorkflowGraph,
} from '$core';

const SAMPLE_NODES: readonly NodeDescriptor[] = [
  {
    kind: 'trigger.action',
    area: 'core',
    area_label: 'Core',
    role: 'trigger',
    category: 'Triggers',
    label: 'Action Input',
    description: 'On-demand input',
    doc_bullets: [],
    side_effect_level: 'pure',
    dynamic_outputs: 'none',
    inputs: [],
    outputs: [{ id: 'out', label: 'Out', type_id: 'flow', doc: '' }],
  },
  {
    kind: 'agent',
    area: 'agents',
    area_label: 'Agents',
    role: 'agent',
    category: 'Agents',
    label: 'Agent',
    description: 'AI worker',
    doc_bullets: [],
    side_effect_level: 'read_only',
    dynamic_outputs: 'agent_exit_ports',
    inputs: [],
    outputs: [{ id: 'result', label: 'Result', type_id: 'json', doc: '' }],
  },
  {
    kind: 'github.pr.review',
    area: 'github',
    area_label: 'GitHub',
    role: 'action',
    category: 'Actions',
    label: 'Submit PR Review',
    description: 'Post PR review',
    doc_bullets: [],
    side_effect_level: 'mutating',
    dynamic_outputs: 'none',
    inputs: [
      {
        id: 'require_approval',
        label: 'Require approval',
        type_id: 'bool',
        mode: 'policy_static',
        default: true,
        doc: '',
        multi: false,
        required: false,
      },
    ],
    outputs: [{ id: 'out', label: 'Out', type_id: 'flow', doc: '' }],
  },
  {
    kind: 'action.github_pr',
    area: 'github',
    area_label: 'GitHub',
    role: 'action',
    category: 'Actions',
    deprecated: true,
    label: 'Legacy GitHub PR',
    description: 'Deprecated',
    doc_bullets: [],
    side_effect_level: 'mutating',
    dynamic_outputs: 'none',
    inputs: [],
    outputs: [{ id: 'out', label: 'Out', type_id: 'flow', doc: '' }],
  },
];

const BASE_GRAPH: WorkflowGraph = {
  schema_version: 1,
  id: 'g1',
  name: 'Demo',
  description: '',
  groups: [],
  nodes: [
    {
      id: 't1',
      kind: 'trigger.action',
      label: 'Start',
      config: {},
      state: 'normal',
      pinned: false,
      collapsed: false,
      ui: { x: 40, y: 80 },
    },
    {
      id: 'a1',
      kind: 'agent',
      label: 'Reviewer',
      config: {},
      state: 'normal',
      pinned: false,
      collapsed: false,
      ui: { x: 360, y: 80 },
    },
    {
      id: 'gh1',
      kind: 'action.github_pr',
      label: 'Post PR',
      config: {},
      state: 'normal',
      pinned: false,
      collapsed: false,
      ui: { x: 700, y: 80 },
    },
  ],
  edges: [
    { id: 'e1', kind: 'flow', from: 't1', from_port: 'out', to: 'a1', to_port: 'entry' },
    { id: 'e2', kind: 'flow', from: 'a1', from_port: 'approve', to: 'gh1', to_port: 'in' },
  ],
};

describe('studio sidebar state', () => {
  it('toggles panels, collapses and restores the last active panel, and clamps drawer width', () => {
    const store = new WorkflowsStore('http://127.0.0.1:7430');
    expect(store.studioSidebarPanel).toBe('templates');
    expect(store.studioSidebarWidth).toBe(STUDIO_SIDEBAR_DEFAULT_WIDTH);

    store.toggleStudioSidebar('nodes');
    expect(store.studioSidebarPanel).toBe('nodes');
    store.toggleStudioSidebar('nodes');
    expect(store.studioSidebarPanel).toBeNull();
    expect(store.studioSidebarLastPanel).toBe('nodes');

    store.setStudioSidebarOpen(true);
    expect(store.studioSidebarPanel).toBe('nodes');
    store.setStudioSidebarOpen(false);
    expect(store.studioSidebarPanel).toBeNull();

    store.setStudioSidebarWidth(90);
    expect(store.studioSidebarWidth).toBe(STUDIO_SIDEBAR_MIN_WIDTH);
    store.setStudioSidebarWidth(999);
    expect(store.studioSidebarWidth).toBe(STUDIO_SIDEBAR_MAX_WIDTH);
    store.setStudioSidebarWidth(312.6);
    expect(store.studioSidebarWidth).toBe(313);
  });
});

describe('workflow catalog presentation', () => {
  it('orders categories and areas, hides deprecated nodes, and adapts graphs to veil-graph', () => {
    const catalog: WorkflowCatalogSnapshot = { schema_version: 1, types: [], nodes: SAMPLE_NODES };
    const active = activeCatalogNodes(catalog);
    expect(active.map((n) => n.kind)).toEqual(['trigger.action', 'agent', 'github.pr.review']);

    const roleGroups = groupCatalogNodes([...active].toReversed());
    expect(roleGroups.map((g) => g.category)).toEqual(['Triggers', 'Agents', 'Actions']);

    const areaGroups = groupCatalogNodesByArea([...active].toReversed());
    expect(areaGroups.map((g) => g.area)).toEqual(['Core', 'Agents', 'GitHub']);

    const adapted = workflowGraphToVeilGraph(BASE_GRAPH, catalog, new Map());
    expect(adapted.nodes).toHaveLength(3);
    expect(adapted.edges).toHaveLength(2);
    expect(adapted.nodes[0]?.badge).toBe('Core');
    expect(adapted.nodes[1]?.badge).toBe('Agents');

    expect(splitInlineCode('Uses `gh` with `{{secret.TOKEN}}` auth.')).toEqual([
      { text: 'Uses ', code: false },
      { text: 'gh', code: true },
      { text: ' with ', code: false },
      { text: '{{secret.TOKEN}}', code: true },
      { text: ' auth.', code: false },
    ]);

    const [triggerNode, agentNode, actionNode] = active;
    if (triggerNode !== undefined && agentNode !== undefined && actionNode !== undefined) {
      expect(nodeSafetyPresentation(triggerNode)).toEqual({ label: 'Pure', tone: 'neutral' });
      expect(nodeSafetyPresentation(agentNode)).toEqual({ label: 'Read-only', tone: 'info' });
      expect(nodeSafetyPresentation(actionNode)).toEqual({ label: 'Approval gate', tone: 'warn' });
    }
  });
});

describe('run-flow labels, partitioning, and flow arrow tangents', () => {
  it('normalizes generic In/Entry/Out labels while preserving branch and data names', () => {
    expect(formatPortTypeLabel('eliv.harness')).toBe('harness');
    expect(formatPortTypeLabel('flow')).toBe('run flow');
    expect(formatPortDisplayLabel({ id: 'in', label: 'In', type_id: 'flow' }, 'input')).toBe('Run');
    expect(formatPortDisplayLabel({ id: 'entry', label: 'Entry', type_id: 'flow' }, 'input')).toBe('Run');
    expect(formatPortDisplayLabel({ id: 'out', label: 'Out', type_id: 'flow' }, 'output')).toBe('Next');
    expect(formatPortDisplayLabel({ id: 'pass', label: 'Pass (0)', type_id: 'flow' }, 'output')).toBe('Pass (0)');
    expect(formatPortDisplayLabel({ id: 'files', label: 'Files', type_id: 'files' }, 'output')).toBe('Files');

    const ins: readonly { readonly id: string; readonly type_id: string }[] = [
      { id: 'entry', type_id: 'flow' },
      { id: 'tools', type_id: 'tool' },
    ];
    const outs: readonly { readonly id: string; readonly type_id: string }[] = [
      { id: 'approve', type_id: 'flow' },
      { id: 'result', type_id: 'json' },
    ];
    const split = partitionPortsByFlow(ins, outs);
    expect(split.flowInputs.map((p) => p.id)).toEqual(['entry']);
    expect(split.dataInputs.map((p) => p.id)).toEqual(['tools']);
    expect(split.flowOutputs.map((p) => p.id)).toEqual(['approve']);
    expect(split.dataOutputs.map((p) => p.id)).toEqual(['result']);

    expect(cubicBezierMidpointAngle({ x: 0, y: 0 }, { x: 200, y: 0 })).toBeCloseTo(0, 4);
    expect(cubicBezierMidpointAngle({ x: 0, y: 0 }, { x: 200, y: 200 })).toBeGreaterThan(0);
    expect(cubicBezierMidpointAngle({ x: 0, y: 200 }, { x: 200, y: 0 })).toBeLessThan(0);
  });
});

describe('workflow graph diff summary', () => {
  it('detects title renames, added/removed/modified nodes, and wire edits', () => {
    expect(diffWorkflowGraphs(BASE_GRAPH, BASE_GRAPH).total).toBe(0);
    const [n0, n1] = BASE_GRAPH.nodes;
    if (n0 === undefined || n1 === undefined) return;
    const edited: WorkflowGraph = {
      ...BASE_GRAPH,
      name: 'Demo v2',
      nodes: [
        n0,
        { ...n1, state: 'bypass' },
        {
          id: 'n_new',
          kind: 'action.github_pr',
          label: 'New Action',
          config: {},
          state: 'normal',
          pinned: false,
          collapsed: false,
          ui: { x: 800, y: 120 },
        },
      ],
      edges: BASE_GRAPH.edges.slice(0, 1),
    };

    const diff = diffWorkflowGraphs(BASE_GRAPH, edited);
    expect(diff.total).toBe(5);
    expect(diff.summary).toBe('5 changes');
    expect(diff.entries.some((e) => e.category === 'template' && e.kind === 'changed')).toBe(true);
    expect(diff.entries.some((e) => e.category === 'node' && e.kind === 'added' && e.title === 'New Action')).toBe(
      true,
    );
    expect(diff.entries.some((e) => e.category === 'node' && e.kind === 'removed' && e.title === 'Post PR')).toBe(true);
    expect(
      diff.entries.some((e) => e.category === 'node' && e.kind === 'changed' && e.detail === 'state → bypass'),
    ).toBe(true);
    expect(diff.entries.some((e) => e.category === 'wire' && e.kind === 'removed')).toBe(true);
  });
});
