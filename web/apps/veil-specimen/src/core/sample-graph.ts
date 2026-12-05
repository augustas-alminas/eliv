import type { GraphDocument, GraphEdgeModel, GraphGroupModel, GraphNodeModel } from 'veil-graph';

export interface SpecimenNodeConfig {
  readonly prompt?: string;
  readonly runner?: string;
  readonly interval?: number;
  readonly approveRequired?: boolean;
  readonly notes?: string;
  readonly repo?: string;
  readonly mode?: string;
}

export interface SpecimenGraphState {
  readonly doc: GraphDocument;
  readonly configs: Readonly<Record<string, SpecimenNodeConfig>>;
}

const SPECIMEN_NODES: readonly GraphNodeModel[] = [
  {
    id: 'trigger',
    title: 'PR event',
    badge: 'GitHub',
    x: 40,
    y: 120,
    width: 248,
    tone: 'neutral',
    inputs: [],
    outputs: [
      { id: 'out', label: 'Next', side: 'output', kind: 'flow', typeId: 'flow', tone: 'neutral' },
      {
        id: 'files',
        label: 'Changed files',
        side: 'output',
        kind: 'data',
        typeId: 'files',
        typeLabel: 'Files',
        tone: 'warn',
      },
      { id: 'pr', label: 'PR metadata', side: 'output', kind: 'data', typeId: 'json', typeLabel: 'JSON', tone: 'info' },
    ],
  },
  {
    id: 'tool-git',
    title: 'Git read',
    badge: 'Tool',
    x: 40,
    y: 360,
    width: 248,
    tone: 'neutral',
    inputs: [],
    outputs: [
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
    ],
  },
  {
    id: 'agent',
    title: 'Review agent',
    badge: 'Agent',
    x: 360,
    y: 100,
    width: 272,
    tone: 'neutral',
    inputs: [
      { id: 'entry', label: 'Run', side: 'input', kind: 'flow', typeId: 'flow', tone: 'neutral' },
      {
        id: 'tools',
        label: 'Tools',
        side: 'input',
        kind: 'data',
        typeId: 'tool',
        typeLabel: 'Tool',
        tone: 'accent',
        shape: 'diamond',
        multi: true,
      },
      { id: 'files', label: 'Files', side: 'input', kind: 'data', typeId: 'files', typeLabel: 'Files', tone: 'warn' },
    ],
    outputs: [
      { id: 'lgtm', label: 'Approve', side: 'output', kind: 'flow', typeId: 'flow', tone: 'ok', pill: true },
      {
        id: 'changes',
        label: 'Request changes',
        side: 'output',
        kind: 'flow',
        typeId: 'flow',
        tone: 'fail',
        pill: true,
      },
      {
        id: 'summary',
        label: 'Summary',
        side: 'output',
        kind: 'data',
        typeId: 'text',
        typeLabel: 'Text',
        tone: 'info',
      },
    ],
  },
  {
    id: 'review-ok',
    title: 'Submit approval',
    badge: 'GitHub',
    x: 720,
    y: 68,
    width: 268,
    tone: 'ok',
    inputs: [
      { id: 'in', label: 'Run', side: 'input', kind: 'flow', typeId: 'flow', tone: 'neutral' },
      { id: 'body', label: 'Body', side: 'input', kind: 'data', typeId: 'text', typeLabel: 'Text', tone: 'info' },
    ],
    outputs: [{ id: 'out', label: 'Next', side: 'output', kind: 'flow', typeId: 'flow', tone: 'neutral' }],
  },
  {
    id: 'review-comment',
    title: 'Post review comment',
    badge: 'GitHub',
    x: 720,
    y: 288,
    width: 268,
    tone: 'neutral',
    inputs: [
      { id: 'in', label: 'Run', side: 'input', kind: 'flow', typeId: 'flow', tone: 'neutral' },
      { id: 'body', label: 'Body', side: 'input', kind: 'data', typeId: 'text', typeLabel: 'Text', tone: 'info' },
    ],
    outputs: [{ id: 'out', label: 'Next', side: 'output', kind: 'flow', typeId: 'flow', tone: 'neutral' }],
  },
];

const SPECIMEN_GROUPS: readonly GraphGroupModel[] = [
  {
    id: 'grp-write',
    title: 'GitHub write actions',
    x: 696,
    y: 16,
    width: 316,
    height: 492,
    tone: 'neutral',
    state: 'normal',
  },
];

const SPECIMEN_EDGES: readonly GraphEdgeModel[] = [
  { id: 'e1', from: 'trigger', fromPort: 'out', to: 'agent', toPort: 'entry', kind: 'flow' },
  { id: 'e2', from: 'trigger', fromPort: 'files', to: 'agent', toPort: 'files', kind: 'data', tone: 'warn' },
  { id: 'e3', from: 'tool-git', fromPort: 'tool', to: 'agent', toPort: 'tools', kind: 'dashed', tone: 'accent' },
  { id: 'e4', from: 'agent', fromPort: 'lgtm', to: 'review-ok', toPort: 'in', kind: 'flow', tone: 'ok' },
  { id: 'e5', from: 'agent', fromPort: 'changes', to: 'review-comment', toPort: 'in', kind: 'flow', tone: 'fail' },
  { id: 'e6', from: 'agent', fromPort: 'summary', to: 'review-ok', toPort: 'body', kind: 'data', tone: 'info' },
];

const SPECIMEN_CONFIGS: Readonly<Record<string, SpecimenNodeConfig>> = {
  trigger: { repo: 'owner/eliv', interval: 120, approveRequired: false },
  'tool-git': { mode: 'diff' },
  agent: {
    runner: 'direct_api',
    notes: 'Check changed files for regressions, missing tests, and security boundaries.',
  },
  'review-ok': { approveRequired: true, prompt: 'LGTM — clean diff and tests green.' },
  'review-comment': { approveRequired: true, prompt: 'Please address the inline notes.' },
};

export function createSpecimenGraph(): SpecimenGraphState {
  return {
    doc: { nodes: [...SPECIMEN_NODES], groups: [...SPECIMEN_GROUPS], edges: [...SPECIMEN_EDGES] },
    configs: { ...SPECIMEN_CONFIGS },
  };
}

export function applyTraceOverlay(doc: GraphDocument, traceMode: boolean): GraphDocument {
  if (!traceMode) return doc;
  const statusById: Readonly<Record<string, 'ok' | 'warn' | 'skipped'>> = {
    trigger: 'ok',
    'tool-git': 'ok',
    agent: 'ok',
    'review-ok': 'warn',
    'review-comment': 'skipped',
  };
  return {
    ...doc,
    nodes: doc.nodes.map((n) => ({ ...n, status: statusById[n.id] ?? 'idle' })),
    edges: doc.edges.map((e) => ({
      ...e,
      active: e.id === 'e1' || e.id === 'e4',
      dimmed: e.id === 'e5',
    })),
  };
}
