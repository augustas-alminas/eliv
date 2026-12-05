import type { ActivityRailItem, Segment, SelectOption } from 'veil-ui';

export const DENSITY_SEGMENTS: readonly Segment[] = [
  { value: 'md', label: 'Default (32px)' },
  { value: 'sm', label: 'Compact (28px)' },
  { value: 'xs', label: 'Canvas (24px)' },
];

export const FILTER_SEGMENTS: readonly Segment[] = [
  { value: 'all', label: 'All' },
  { value: 'waiting', label: 'Waiting' },
  { value: 'running', label: 'Running' },
  { value: 'done', label: 'Done' },
];

export const RUNNER_OPTIONS: readonly SelectOption[] = [
  { value: 'direct_api', label: 'Direct API' },
  { value: 'local_pty', label: 'Local PTY' },
  { value: 'managed', label: 'Managed (Phase 2)', disabled: true },
];

export const RAIL_ITEMS: readonly ActivityRailItem[] = [
  { id: 'templates', label: 'Templates', icon: 'layers', badge: 4 },
  { id: 'nodes', label: 'Nodes', icon: 'box' },
  { id: 'inspector', label: 'Inspector', icon: 'sliders' },
];

export const LIST_RECORDS = [
  { id: 'pr-review', title: 'PR Review Gate', meta: '9 nodes · starter', side: 'Active' },
  { id: 'test-triage', title: 'Test Failure Triage', meta: '8 nodes · starter', side: 'Ready' },
  { id: 'daily-agenda', title: 'Daily Agenda', meta: '5 nodes · starter', side: 'Scheduled' },
] as const;
