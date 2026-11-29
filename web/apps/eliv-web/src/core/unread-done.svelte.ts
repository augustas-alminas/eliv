/* oxlint-disable typescript/prefer-readonly-parameter-types -- ReadonlySet parameters are only read or copied */
import type { SessionView } from './types';

function removeId(current: ReadonlySet<string>, id: string): ReadonlySet<string> {
  if (!current.has(id)) return current;
  const next = new Set(current);
  next.delete(id);
  return next;
}

function addId(current: ReadonlySet<string>, id: string): ReadonlySet<string> {
  if (current.has(id)) return current;
  return new Set([...current, id]);
}

function isEligible(session: SessionView): boolean {
  return session.status === 'idle' && session.pty_alive && session.parent_session_id === null;
}

/**
 * Computes the next set of one-shot "done / needs input" session IDs after a live `session.upsert`.
 * Honors the daemon-owned `session.unread_done` flag when present, falling back to local
 * working/starting -> idle transitions when omitted in isolated tests.
 */
export function nextUnreadOnUpsert(
  current: ReadonlySet<string>,
  prev: SessionView | undefined,
  next: SessionView,
  isViewed: boolean,
): ReadonlySet<string> {
  if (!isEligible(next) || isViewed) return removeId(current, next.id);
  if (next.unread_done === true) return addId(current, next.id);
  if (next.unread_done === false) return removeId(current, next.id);
  const finishedWork = prev !== undefined && (prev.status === 'working' || prev.status === 'starting');
  return finishedWork ? addId(current, next.id) : current;
}

/** Reconciles unread IDs against the daemon's bootstrap snapshot. */
export function reconcileUnreadIds(
  current: ReadonlySet<string>,
  sessions: readonly SessionView[],
): ReadonlySet<string> {
  const next = new Set<string>();
  for (const s of sessions) {
    if (!isEligible(s)) continue;
    if (s.unread_done === true || (s.unread_done === undefined && current.has(s.id))) {
      next.add(s.id);
    }
  }
  if (next.size === current.size && [...next].every((id) => current.has(id))) return current;
  return next;
}

/** Reactive view over daemon-owned `unread_done` flags (zero browser storage). */
export class UnreadDoneStore {
  ids = $state<ReadonlySet<string>>(new Set());
  #ack: ((sessionId: string) => Promise<void>) | null = null;

  bindAck(ack: (sessionId: string) => Promise<void>): void {
    this.#ack = ack;
  }

  has(id: string): boolean {
    return this.ids.has(id);
  }

  clear(id: string, notifyServer = true): void {
    const had = this.ids.has(id);
    if (had) this.ids = removeId(this.ids, id);
    if (had && notifyServer) void this.#ack?.(id);
  }

  reconcileBootstrap(sessions: readonly SessionView[]): void {
    this.ids = reconcileUnreadIds(this.ids, sessions);
  }

  onUpsert(prev: SessionView | undefined, next: SessionView, isViewed: boolean): void {
    if (isViewed && next.unread_done === true) void this.#ack?.(next.id);
    const updated = nextUnreadOnUpsert(this.ids, prev, next, isViewed);
    if (updated !== this.ids) this.ids = updated;
  }

  bindFocusClear(getViewedSessionId: () => string | null): () => void {
    const clearViewed = (): void => {
      if (document.hidden || !document.hasFocus()) return;
      const id = getViewedSessionId();
      if (id !== null) this.clear(id);
    };
    globalThis.addEventListener('focus', clearViewed);
    document.addEventListener('visibilitychange', clearViewed);
    return () => {
      globalThis.removeEventListener('focus', clearViewed);
      document.removeEventListener('visibilitychange', clearViewed);
    };
  }
}
