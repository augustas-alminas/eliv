/* oxlint-disable prefer-readonly-parameter-types -- manages overview filtering, sorting, and dashboard actions */
import type { Column, IconName, MenuEntry, Segment, SortState, Toaster } from 'veil-ui';
import { isOwnOpenPullRequest, sessionWorkLabel, type HookMode, type SessionView, type WorkbenchStore } from '$core';

export type OverviewFilter = 'all' | 'live' | 'attention' | 'settled';

export interface OverviewKpi {
  readonly id: string;
  readonly label: string;
  readonly value: number;
  readonly sub: string;
  readonly icon: IconName;
  readonly tone: 'warn' | 'info' | 'ok' | 'neutral';
  readonly filter: OverviewFilter;
}

export const OVERVIEW_SEGMENTS: readonly Segment[] = [
  { value: 'all', label: 'All' },
  { value: 'live', label: 'Live' },
  { value: 'attention', label: 'Waiting' },
  { value: 'settled', label: 'Settled' },
];

export function attentionSummary(waitingSessions: readonly SessionView[]): string {
  const waiting = waitingSessions.filter((s) => s.status === 'waiting').length;
  const failed = waitingSessions.length - waiting;
  if (waiting > 0 && failed > 0) return `${String(waiting)} waiting · ${String(failed)} failed`;
  if (failed > 0) return `${String(failed)} failed`;
  return `${String(waiting)} waiting`;
}

function attentionSub(waiting: number, failed: number): string {
  if (waiting === 0 && failed === 0) return '';
  if (waiting > 0 && failed > 0) return 'Waiting or failed';
  return failed > 0 ? 'Failed' : 'Waiting for input';
}

function kpi(
  id: string,
  label: string,
  value: number,
  sub: string,
  icon: IconName,
  tone: OverviewKpi['tone'],
  filter: OverviewFilter,
): OverviewKpi {
  return { id, label, value, sub, icon, tone, filter };
}

export function overviewKpis(store: WorkbenchStore): readonly OverviewKpi[] {
  const attention = store.waitingSessions.length;
  const waiting = store.waitingSessions.filter((s) => s.status === 'waiting').length;
  const working = store.workingSessions.length;
  const live = store.liveSessions.length;
  const projCount = store.projects.length;
  const settled = store.settledSessions.length;
  return [
    kpi(
      'attention',
      'Needs attention',
      attention,
      attentionSub(waiting, attention - waiting),
      'bell',
      attention > 0 ? 'warn' : 'neutral',
      'attention',
    ),
    kpi('working', 'Active agents', working, '', 'activity', working > 0 ? 'info' : 'neutral', 'live'),
    kpi('live', 'Live terminals', live, '', 'terminal', live > 0 ? 'ok' : 'neutral', 'live'),
    kpi(
      'total',
      'Saved sessions',
      store.rootSessions.length,
      `${String(projCount)} ${projCount === 1 ? 'project' : 'projects'} · ${String(settled)} settled`,
      'layers',
      'neutral',
      'all',
    ),
  ];
}

export function shortHookMode(mode: HookMode): string {
  if (mode === 'ephemeral_cli') return 'ephemeral';
  if (mode === 'project_local') return 'per-project';
  return 'built-in';
}

export function sessionColumns(store: WorkbenchStore): readonly Column<SessionView>[] {
  const projectOf = (s: SessionView): string => store.projectById.get(s.project_id)?.name ?? s.project_id;
  return [
    { key: 'title', label: 'Session', sort: (a, b) => a.title.localeCompare(b.title) },
    { key: 'project', label: 'Project', nowrap: true, sort: (a, b) => projectOf(a).localeCompare(projectOf(b)) },
    { key: 'status', label: 'Status', fit: true, sort: (a, b) => a.status.localeCompare(b.status) },
    { key: 'branch', label: 'Work', mono: true, hideNarrow: true },
    {
      key: 'activity',
      label: 'Activity',
      num: true,
      nowrap: true,
      sort: (a, b) => a.last_activity_at - b.last_activity_at,
    },
    { key: 'actions', label: '', fit: true },
  ];
}

export class OverviewControl {
  filter = $state<OverviewFilter>('all');
  query = $state('');
  sort = $state<SortState | null>({ key: 'activity', direction: 'descending' });
  visibleLimit = $state(40);

  toggleFilter(next: OverviewFilter): void {
    this.filter = this.filter === next && next !== 'all' ? 'all' : next;
    this.visibleLimit = 40;
  }

  filteredSessions(store: WorkbenchStore): readonly SessionView[] {
    const q = this.query.trim().toLowerCase();
    return store.rootSessions
      .filter((s) => {
        if (this.filter === 'live') return s.pty_alive;
        if (this.filter === 'attention') return s.status === 'waiting' || s.status === 'error';
        if (this.filter === 'settled') return s.status === 'settled';
        return true;
      })
      .filter((s) => {
        if (q === '') return true;
        const projName = store.projectById.get(s.project_id)?.name.toLowerCase() ?? '';
        const matchesPr = (s.prs ?? []).some(
          (pr) =>
            isOwnOpenPullRequest(pr) && (`#${String(pr.number)}`.includes(q) || pr.title.toLowerCase().includes(q)),
        );
        return (
          s.title.toLowerCase().includes(q) ||
          s.profile_name.toLowerCase().includes(q) ||
          projName.includes(q) ||
          sessionWorkLabel(s).toLowerCase().includes(q) ||
          matchesPr
        );
      });
  }

  rowMenuEntries(store: WorkbenchStore, session: SessionView, toaster: Toaster): readonly MenuEntry[] {
    const isSettled = session.status === 'settled';
    return [
      {
        label: session.pty_alive ? 'Open terminal' : 'Open transcript',
        icon: session.pty_alive ? 'terminal' : 'book',
        act: () => {
          store.selectSession(session.id);
        },
      },
      session.pty_alive
        ? {
            label: 'Stop terminal',
            icon: 'stop',
            act: () => {
              void this.stop(store, session.id, toaster);
            },
          }
        : {
            label: 'Resume in terminal',
            icon: 'play',
            act: () => {
              void this.resume(store, session.id, toaster);
            },
          },
      {
        label: isSettled ? 'Reopen session' : 'Settle session',
        icon: isSettled ? 'play' : 'check',
        act: () => {
          void this.settle(store, session.id, !isSettled, toaster);
        },
      },
      'separator',
      {
        label: 'Delete session…',
        icon: 'trash',
        danger: true,
        act: () => {
          store.requestDeleteSession(session.id);
        },
      },
    ];
  }

  async resume(store: WorkbenchStore, id: string, toaster: Toaster): Promise<void> {
    try {
      await store.resumeSession(id);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Resume failed');
    }
  }

  async stop(store: WorkbenchStore, id: string, toaster: Toaster): Promise<void> {
    try {
      await store.killSession(id);
      toaster.show('Terminal stopped');
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Stop failed');
    }
  }

  async settle(store: WorkbenchStore, id: string, settled: boolean, toaster: Toaster): Promise<void> {
    try {
      if (settled) {
        const res = await store.requestSettleSession(id);
        if (res === 'confirmed') toaster.show('Session settled');
        return;
      }
      await store.settleSession(id, false);
      toaster.show('Session reopened');
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Update failed');
    }
  }
}
