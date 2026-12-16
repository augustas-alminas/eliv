import type { PullRequest, SessionStatus, SessionView } from './types';

export interface StatusPresentation {
  readonly tone: 'neutral' | 'ok' | 'warn' | 'fail' | 'info' | 'unknown';
  readonly live: boolean;
  readonly label: string;
}

export type SessionStatusBadgeKind = 'spinner' | 'warn' | 'fail' | 'ok' | 'ready' | 'muted';

export interface SessionStatusBadgeModel {
  readonly kind: SessionStatusBadgeKind;
  readonly tone: StatusPresentation['tone'];
  readonly label: string;
}

export function sessionStatusPresentation(status: SessionStatus, ptyAlive: boolean): StatusPresentation {
  if (status === 'working') return { tone: 'info', live: true, label: 'Working' };
  if (status === 'waiting') return { tone: 'warn', live: true, label: 'Waiting' };
  if (status === 'starting') return { tone: 'info', live: true, label: 'Starting' };
  if (status === 'error') return { tone: 'fail', live: false, label: 'Error' };
  if (status === 'settled') return { tone: 'neutral', live: false, label: 'Settled' };
  return ptyAlive ? { tone: 'ok', live: false, label: 'Ready' } : { tone: 'neutral', live: false, label: 'Stopped' };
}

export function delegationStatePresentation(session: SessionView): StatusPresentation {
  if (session.status === 'waiting') return { tone: 'warn', live: true, label: 'Waiting for you' };
  const state = session.delegation?.state;
  if (state === 'queued') return { tone: 'neutral', live: true, label: 'Queued' };
  if (state === 'running') return { tone: 'info', live: true, label: 'Running' };
  if (state === 'replied') return { tone: 'ok', live: false, label: 'Replied' };
  if (state === 'failed') return { tone: 'fail', live: false, label: 'Failed' };
  if (state === 'cancelled') return { tone: 'neutral', live: false, label: 'Cancelled' };
  return sessionStatusPresentation(session.status, session.pty_alive);
}

/** True when a non-delegated session is in its default live Ready state (hidden in the session header bar). */
export function isDefaultReadySession(session: SessionView): boolean {
  return session.kind !== 'delegated' && session.status === 'idle' && session.pty_alive;
}

/** True when a non-delegated idle session has no live terminal (dimmed on rail cards). */
export function isStoppedIdleSession(session: SessionView): boolean {
  return session.kind !== 'delegated' && session.status === 'idle' && !session.pty_alive;
}

/** Classifies a session's status for non-cube UI surfaces (session header bar and hover preview). */
export function sessionStatusBadge(session: SessionView): SessionStatusBadgeModel {
  const info =
    session.kind === 'delegated'
      ? delegationStatePresentation(session)
      : sessionStatusPresentation(session.status, session.pty_alive);
  if (info.tone === 'warn') return { kind: 'warn', tone: 'warn', label: info.label };
  if (info.tone === 'fail') return { kind: 'fail', tone: 'fail', label: info.label };
  if (info.live) return { kind: 'spinner', tone: info.tone, label: info.label };
  if (isDefaultReadySession(session)) return { kind: 'ready', tone: 'ok', label: info.label };
  if (info.tone === 'ok') return { kind: 'ok', tone: 'ok', label: info.label };
  return { kind: 'muted', tone: info.tone, label: info.label };
}

/** Human-readable error detail for an errored session, falling back to its exit code when no output was captured. */
export function sessionErrorDetail(session: SessionView): string | null {
  const msg = session.error_message?.trim() ?? '';
  if (msg !== '') return msg;
  if (session.status !== 'error') return null;
  return session.exit_code === null
    ? 'Session exited with an error'
    : `Process exited with code ${String(session.exit_code)}`;
}

const CHILD_COUNT_ORDER = ['waiting', 'running', 'queued', 'replied', 'failed', 'cancelled'] as const;
type ChildBucket = (typeof CHILD_COUNT_ORDER)[number];

function childBucket(child: SessionView): ChildBucket | null {
  return child.status === 'waiting' ? 'waiting' : (child.delegation?.state ?? null);
}

/** One-line git snapshot, e.g. `master · +37 −14 · 5 changed`; empty when nothing is known. */
/** The one line of git work a session shows on its card, hover and in the Overview (docs/workspaces.md). */
export interface WorkLine {
  /** The task, branch or repo it names; `null` when only totals are known. */
  readonly label: string | null;
  /** How many other tasks the session also changed. */
  readonly extra: number;
  readonly insertions: number;
  readonly deletions: number;
  /** `session`: the session's own work (wrapper workspace); `repo`: the repo's state as a whole (single repo). */
  readonly source: 'session' | 'repo';
}

/** A wrapper-workspace session's own work summary, else its repo's branch and working totals; `null` when neither. */
export function sessionWorkLine(session: SessionView): WorkLine | null {
  if (session.work !== undefined) {
    const { label, extra, insertions, deletions } = session.work;
    return { label, extra, insertions, deletions, source: 'session' };
  }
  const insertions = session.git_insertions ?? 0;
  const deletions = session.git_deletions ?? 0;
  if (session.git_branch === null && insertions === 0 && deletions === 0) return null;
  return { label: session.git_branch, extra: 0, insertions, deletions, source: 'repo' };
}

/** The session's primary own open/draft pull request for compact surfaces (rail cards, hover, Overview table). */
export function primaryPullRequest(session: SessionView): PullRequest | null {
  return session.prs?.find((pr) => pr.own && (pr.state === 'open' || pr.state === 'draft')) ?? null;
}

/** The tone of a pull request's checks dot. */
export function prChecksTone(checks: PullRequest['checks']): 'ok' | 'fail' | 'warn' | 'neutral' {
  if (checks === 'passing') return 'ok';
  if (checks === 'failing') return 'fail';
  if (checks === 'pending') return 'warn';
  return 'neutral';
}

/** The work label search matches on: a wrapper session's task, else its branch. */
export function sessionWorkLabel(session: SessionView): string {
  return session.work?.label ?? session.git_branch ?? '';
}

/** Counter for a parent's delegated children, e.g. `1 running · 2 replied`. */
export function summarizeChildCounts(children: readonly SessionView[]): string {
  const counts = new Map<ChildBucket, number>();
  for (const child of children) {
    const bucket = childBucket(child);
    if (bucket !== null) counts.set(bucket, (counts.get(bucket) ?? 0) + 1);
  }
  return CHILD_COUNT_ORDER.flatMap((bucket) => {
    const n = counts.get(bucket) ?? 0;
    return n > 0 ? [`${String(n)} ${bucket}`] : [];
  }).join(' · ');
}

/** Children shown inline under their parent: work in flight or waiting on the user. */
export function isActiveChild(child: SessionView): boolean {
  if (child.status === 'settled') return false;
  const state = child.delegation?.state;
  return child.status === 'waiting' || state === 'running' || state === 'queued';
}

/** All children of a parent, active ones first, then most recent activity. */
export function orderChildren(children: readonly SessionView[]): readonly SessionView[] {
  return children.toSorted(
    (a, b) => Number(isActiveChild(b)) - Number(isActiveChild(a)) || b.last_activity_at - a.last_activity_at,
  );
}

/**
 * Settle/Reopen action offered for a session. Settled is a whole-task state owned by the parent,
 * so a delegated child only offers Reopen, and only to repair a child settled on its own while
 * its parent is still open.
 */
export function settleActionFor(session: SessionView, parent: SessionView | undefined): 'settle' | 'reopen' | null {
  if (session.kind !== 'delegated') return session.status === 'settled' ? 'reopen' : 'settle';
  return session.status === 'settled' && parent?.status !== 'settled' ? 'reopen' : null;
}

/** True when a live session has active work in flight or awaits user input, so interrupting it warrants a confirmation step. */
export function isRunningSession(session: SessionView): boolean {
  if (!session.pty_alive) return false;
  if (session.status === 'working' || session.status === 'waiting' || session.status === 'starting') return true;
  if (session.kind === 'delegated') {
    const state = session.delegation?.state;
    return state === 'running' || state === 'queued';
  }
  return false;
}

export interface RailQuickActions {
  /** Direct 1-click resume on stopped non-settled cards (never kills a live PTY). */
  readonly resume: boolean;
  /** Direct 1-click settle/reopen only when no live PTY will be stopped. */
  readonly settle: 'settle' | 'reopen' | null;
}

/**
 * Risk-aware direct hover actions for a rail card.
 * Live sessions never expose 1-click Stop or Settle on hover because both terminate the live PTY;
 * stopped sessions safely expose 1-click Resume and Settle (reopenable via Undo), and settled cards Reopen.
 */
export function railQuickActionsFor(session: SessionView, parent?: SessionView): RailQuickActions {
  const settleAction = settleActionFor(session, parent);
  if (session.pty_alive) return { resume: false, settle: null };
  if (session.status === 'settled') {
    return { resume: false, settle: settleAction === 'reopen' ? 'reopen' : null };
  }
  return { resume: true, settle: settleAction === 'settle' ? 'settle' : null };
}
