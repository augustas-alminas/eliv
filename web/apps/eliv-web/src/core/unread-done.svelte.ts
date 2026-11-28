/* oxlint-disable typescript/prefer-readonly-parameter-types -- ReadonlySet parameters are only read or copied */
import type { SessionView } from './types';

const STORAGE_KEY = 'eliv.unreadDoneSessions';
const MAX_STORED_IDS = 100;

function readStoredUnread(): ReadonlySet<string> {
  try {
    const raw = globalThis.localStorage.getItem(STORAGE_KEY);
    if (raw === null) return new Set();
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return new Set();
    const ids = parsed
      .filter((item): item is string => typeof item === 'string' && item !== '')
      .slice(0, MAX_STORED_IDS);
    return new Set(ids);
  } catch {
    return new Set();
  }
}

function writeStoredUnread(ids: ReadonlySet<string>): void {
  try {
    globalThis.localStorage.setItem(STORAGE_KEY, JSON.stringify([...ids].slice(0, MAX_STORED_IDS)));
  } catch {
    // Ignore storage quota or private-mode errors.
  }
}

function removeId(current: ReadonlySet<string>, id: string): ReadonlySet<string> {
  if (!current.has(id)) return current;
  const next = new Set(current);
  next.delete(id);
  return next;
}

/**
 * Computes the next set of one-shot "done / needs input" session IDs after a live `session.upsert`.
 * Marks only root interactive sessions transitioning from working/starting -> idle while not actively viewed,
 * and clears whenever a session resumes working, settles, loses its PTY, or is viewed.
 */
export function nextUnreadOnUpsert(
  current: ReadonlySet<string>,
  prev: SessionView | undefined,
  next: SessionView,
  isViewed: boolean,
): ReadonlySet<string> {
  if (next.status !== 'idle' || !next.pty_alive || next.parent_session_id !== null) {
    return removeId(current, next.id);
  }
  if (isViewed) return removeId(current, next.id);
  const finishedWork = prev !== undefined && (prev.status === 'working' || prev.status === 'starting');
  if (!finishedWork || current.has(next.id)) return current;
  return new Set([...current, next.id]);
}

/** Prunes stored unread IDs after bootstrap (never adds new IDs on cold load). */
export function reconcileUnreadIds(
  current: ReadonlySet<string>,
  sessions: readonly SessionView[],
): ReadonlySet<string> {
  if (current.size === 0) return current;
  const eligible = new Set(
    sessions.filter((s) => s.status === 'idle' && s.pty_alive && s.parent_session_id === null).map((s) => s.id),
  );
  let changed = false;
  const next = new Set<string>();
  for (const id of current) {
    if (eligible.has(id)) next.add(id);
    else changed = true;
  }
  return changed ? next : current;
}

export class UnreadDoneStore {
  ids = $state<ReadonlySet<string>>(readStoredUnread());

  has(id: string): boolean {
    return this.ids.has(id);
  }

  clear(id: string): void {
    const next = removeId(this.ids, id);
    if (next !== this.ids) this.#set(next);
  }

  reconcileBootstrap(sessions: readonly SessionView[]): void {
    const next = reconcileUnreadIds(this.ids, sessions);
    if (next !== this.ids) this.#set(next);
  }

  onUpsert(prev: SessionView | undefined, next: SessionView, isViewed: boolean): void {
    const updated = nextUnreadOnUpsert(this.ids, prev, next, isViewed);
    if (updated !== this.ids) this.#set(updated);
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

  #set(next: ReadonlySet<string>): void {
    this.ids = next;
    writeStoredUnread(next);
  }
}
