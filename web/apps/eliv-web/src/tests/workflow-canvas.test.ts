import { describe, expect, it } from 'vitest';
import {
  canConnectTypes,
  connectGraphPorts,
  copyGraphSelection,
  cubicBezierPath,
  diffWorkflowGraphs,
  filterCatalogForConnection,
  fitGraphToViewport,
  formatPortTypeLabel,
  GraphHistory,
  groupCatalogNodes,
  groupSelectionIntoContainer,
  INITIAL_VIEWPORT,
  matchesPortTypeStrictly,
  nodeSafetyPresentation,
  nodesInsideGroup,
  packSelectionToSubgraph,
  pasteGraphClipboard,
  resolveNodeOutputs,
  screenToWorld,
  setSelectionNodeState,
  snapPoint,
  splitInlineCode,
  STUDIO_SIDEBAR_DEFAULT_WIDTH,
  STUDIO_SIDEBAR_MAX_WIDTH,
  STUDIO_SIDEBAR_MIN_WIDTH,
  unpackSubgraphNode,
  WorkflowsStore,
  worldToScreen,
  zoomViewportAt,
  type WorkflowCatalogSnapshot,
  type WorkflowGraph,
} from '$core';

const TEST_CATALOG: WorkflowCatalogSnapshot = {
  schema_version: 1,
  types: [
    { id: 'flow', label: 'Flow', kind: 'primitive', socket_shape: 'diamond' },
    { id: 'text', label: 'Text', kind: 'primitive', socket_shape: 'circle' },
    { id: 'bool', label: 'Bool', kind: 'primitive', socket_shape: 'circle' },
    { id: 'json', label: 'JSON', kind: 'primitive', socket_shape: 'square' },
    { id: 'eliv.harness', label: 'Harness', kind: 'dynamic_enum', socket_shape: 'circle' },
  ],
  nodes: [
    {
      kind: 'trigger.action',
      category: 'Triggers',
      label: 'Action Input',
      description: 'On-demand input',
      doc_bullets: [],
      side_effect_level: 'pure',
      dynamic_outputs: 'none',
      inputs: [],
      outputs: [
        { id: 'out', label: 'Out', type_id: 'flow', doc: '' },
        { id: 'notes', label: 'Notes', type_id: 'text', doc: '' },
      ],
    },
    {
      kind: 'agent',
      category: 'Agents',
      label: 'Agent',
      description: 'AI worker',
      doc_bullets: [],
      side_effect_level: 'read_only',
      dynamic_outputs: 'agent_exit_ports',
      inputs: [
        { id: 'entry', label: 'Entry', type_id: 'flow', mode: 'wire_only', doc: '', multi: true, required: true },
        {
          id: 'instructions',
          label: 'Instructions',
          type_id: 'text',
          mode: 'widget_or_wire',
          widget: 'multiline',
          doc: '',
          multi: false,
          required: false,
        },
        {
          id: 'max_turns',
          label: 'Max turns',
          type_id: 'number',
          mode: 'policy_static',
          widget: 'number_stepper',
          doc: '',
          multi: false,
          required: false,
        },
      ],
      outputs: [{ id: 'result', label: 'Result', type_id: 'json', doc: '' }],
    },
    {
      kind: 'action.github_pr',
      category: 'Outputs',
      label: 'GitHub PR',
      description: 'Post PR review',
      doc_bullets: [],
      side_effect_level: 'mutating',
      dynamic_outputs: 'none',
      inputs: [
        { id: 'in', label: 'In', type_id: 'flow', mode: 'wire_only', doc: '', multi: true, required: true },
        {
          id: 'body',
          label: 'Body',
          type_id: 'text',
          mode: 'widget_or_wire',
          widget: 'multiline',
          doc: '',
          multi: false,
          required: false,
        },
        {
          id: 'require_approval',
          label: 'Require approval',
          type_id: 'bool',
          mode: 'policy_static',
          widget: 'bool_toggle',
          doc: '',
          multi: false,
          required: false,
        },
      ],
      outputs: [{ id: 'out', label: 'Out', type_id: 'flow', doc: '' }],
    },
  ],
};

function sampleGraph(): WorkflowGraph {
  return {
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
        config: {
          outputs: [
            { port: 'approve', label: 'Approve' },
            { port: 'reject', label: 'Reject' },
          ],
        },
        state: 'normal',
        pinned: false,
        collapsed: false,
        ui: { x: 360, y: 80 },
      },
      {
        id: 'gh1',
        kind: 'action.github_pr',
        label: 'Post PR',
        config: { require_approval: true },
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
}

describe('headless canvas geometry', () => {
  it('round-trips screen/world coordinates and preserves cursor anchor during zoom', () => {
    const anchor = { x: 420, y: 260 };
    const before = screenToWorld(anchor, INITIAL_VIEWPORT);
    const zoomed = zoomViewportAt(INITIAL_VIEWPORT, anchor, 1.5);
    const after = worldToScreen(before, zoomed);
    expect(after.x).toBeCloseTo(anchor.x, 4);
    expect(after.y).toBeCloseTo(anchor.y, 4);
  });

  it('snaps coordinates, fits graphs, computes Bezier paths, and checks dynamic group containment', () => {
    expect(snapPoint({ x: 31, y: 49 }, true, 20)).toEqual({ x: 40, y: 40 });
    const g = sampleGraph();
    const fit = fitGraphToViewport(g.nodes, g.groups, 1000, 600);
    expect(fit.zoom).toBeGreaterThan(0.25);
    expect(cubicBezierPath({ x: 0, y: 0 }, { x: 200, y: 100 })).toContain('C ');
    const grouped = groupSelectionIntoContainer(g, new Set(['a1', 'gh1']), 'Review');
    expect(grouped.groupId).not.toBeNull();
    const grp = grouped.graph.groups[0];
    expect(grp).toBeDefined();
    if (grp !== undefined) {
      expect(nodesInsideGroup(grp, grouped.graph.nodes)).toEqual(['a1', 'gh1']);
    }
  });
});

describe('headless canvas ports and validation rules', () => {
  it('resolves dynamic agent exit ports, enforces policy_static non-wirability, and prevents cycles', () => {
    const g = sampleGraph();
    const agentNode = g.nodes[1];
    expect(agentNode).toBeDefined();
    if (agentNode !== undefined) {
      expect(resolveNodeOutputs(agentNode, TEST_CATALOG).map((p) => p.id)).toEqual(['approve', 'reject', 'result']);
    }

    expect(canConnectTypes('text', 'eliv.harness', TEST_CATALOG)).toBe(true);
    expect(canConnectTypes('flow', 'text', TEST_CATALOG)).toBe(false);

    // policy_static field cannot be wired
    const policyAttempt = connectGraphPorts(g, 't1', 'notes', 'gh1', 'require_approval', TEST_CATALOG);
    expect(policyAttempt.error).toContain('cannot be wired');

    // cycle prevented
    const cycleAttempt = connectGraphPorts(g, 'gh1', 'out', 't1', 'entry', TEST_CATALOG);
    expect(cycleAttempt.error).not.toBeNull();

    // Drag-from-output connection filtering uses strict type matching (no JSON-widget noise, no source-only primitives/triggers)
    const compatText = filterCatalogForConnection(TEST_CATALOG, 'from_output', 'text');
    expect(compatText.map((n) => n.kind)).toEqual(['agent', 'action.github_pr']);

    expect(matchesPortTypeStrictly('files', 'json', TEST_CATALOG)).toBe(false);
    expect(canConnectTypes('files', 'json', TEST_CATALOG)).toBe(true);
    expect(filterCatalogForConnection(TEST_CATALOG, 'from_output', 'files')).toEqual([]);
    expect(filterCatalogForConnection(TEST_CATALOG, 'from_input', 'text').map((n) => n.kind)).toEqual([
      'trigger.action',
    ]);
  });
});

describe('headless canvas history, copy/paste, states, and subgraphs', () => {
  it('supports undo/redo, copy/paste, bypass/mute states, and subgraph pack/unpack round-trips', () => {
    const g0 = sampleGraph();
    const history = new GraphHistory();
    history.push(g0);

    const muted = setSelectionNodeState(g0, new Set(['gh1']), new Set(), 'bypass');
    expect(muted.nodes.find((n) => n.id === 'gh1')?.state).toBe('bypass');
    expect(history.undo(muted)?.nodes.find((n) => n.id === 'gh1')?.state).toBe('normal');
    expect(history.redo(g0)?.nodes.find((n) => n.id === 'gh1')?.state).toBe('bypass');

    const clip = copyGraphSelection(g0, new Set(['a1', 'gh1']));
    const pasted = pasteGraphClipboard(g0, clip, 40);
    expect(pasted.pastedIds).toHaveLength(2);
    expect(pasted.graph.nodes).toHaveLength(5);

    // Pack a1 + gh1 into an inline subgraph, verify boundary ports, then unpack cleanly!
    const packed = packSelectionToSubgraph(g0, new Set(['a1', 'gh1']), TEST_CATALOG, 'Review Block');
    expect(packed.subgraphNodeId).not.toBeNull();
    expect(packed.graph.nodes).toHaveLength(2);
    const subNode = packed.graph.nodes.find((n) => n.id === packed.subgraphNodeId);
    expect(subNode?.subgraph?.inputs).toHaveLength(1);
    expect(packed.graph.edges[0]?.to).toBe(packed.subgraphNodeId);

    if (packed.subgraphNodeId !== null) {
      const unpacked = unpackSubgraphNode(packed.graph, packed.subgraphNodeId);
      expect(unpacked.nodes).toHaveLength(3);
      expect(unpacked.edges.some((e) => e.from === 't1' && e.to === 'a1')).toBe(true);
      expect(unpacked.edges.some((e) => e.from === 'a1' && e.to === 'gh1')).toBe(true);
    }
  });
});

describe('studio sidebar state', () => {
  it('toggles panels, collapses and restores the last active panel, and clamps drawer width', () => {
    const store = new WorkflowsStore('http://127.0.0.1:7430');
    expect(store.studioSidebarPanel).toBe('templates');
    expect(store.studioSidebarWidth).toBe(STUDIO_SIDEBAR_DEFAULT_WIDTH);

    store.toggleStudioSidebar('nodes');
    expect(store.studioSidebarPanel).toBe('nodes');
    expect(store.studioSidebarLastPanel).toBe('nodes');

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

describe('workflow catalog presentation helpers', () => {
  it('orders categories along the workflow pipeline and formats inline code and safety labels', () => {
    const groups = groupCatalogNodes([...TEST_CATALOG.nodes].toReversed());
    expect(groups.map((g) => g.category)).toEqual(['Triggers', 'Agents', 'Outputs']);

    expect(splitInlineCode('Uses `gh` with `{{secret.TOKEN}}` auth.')).toEqual([
      { text: 'Uses ', code: false },
      { text: 'gh', code: true },
      { text: ' with ', code: false },
      { text: '{{secret.TOKEN}}', code: true },
      { text: ' auth.', code: false },
    ]);

    const triggerNode = TEST_CATALOG.nodes[0];
    const agentNode = TEST_CATALOG.nodes[1];
    expect(triggerNode).toBeDefined();
    expect(agentNode).toBeDefined();
    if (triggerNode !== undefined && agentNode !== undefined) {
      expect(nodeSafetyPresentation(triggerNode)).toEqual({ label: 'Pure', tone: 'neutral' });
      expect(nodeSafetyPresentation(agentNode)).toEqual({ label: 'Read-only', tone: 'info' });
    }
    expect(
      nodeSafetyPresentation({
        side_effect_level: 'mutating',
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
      }),
    ).toEqual({ label: 'Approval gate', tone: 'warn' });
    expect(formatPortTypeLabel('eliv.harness')).toBe('harness');
  });
});

describe('workflow graph diff summary', () => {
  it('detects title renames, added/removed/modified nodes, and wire edits', () => {
    const saved = sampleGraph();
    expect(diffWorkflowGraphs(saved, saved).total).toBe(0);

    const [n0, n1] = saved.nodes;
    expect(n0).toBeDefined();
    expect(n1).toBeDefined();
    if (n0 === undefined || n1 === undefined) return;
    const edited: WorkflowGraph = {
      ...saved,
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
      edges: saved.edges.slice(0, 1),
    };

    const diff = diffWorkflowGraphs(saved, edited);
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
