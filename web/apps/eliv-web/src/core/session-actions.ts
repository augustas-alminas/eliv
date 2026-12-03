/* oxlint-disable prefer-readonly-parameter-types -- binds live WorkbenchStore and Toaster callbacks */
import type { MenuEntry, ToastAction } from 'veil-ui';
import { settleActionFor } from './status';
import type { SessionView } from './types';

/** Minimal toaster surface needed by session lifecycle actions. */
export interface SessionActionToaster {
  show(message: string, action?: ToastAction): number;
}

/** Minimal workbench store surface needed by session lifecycle actions. */
export interface SessionActionStore {
  readonly sessionById: ReadonlyMap<string, SessionView>;
  killSession(id: string): Promise<SessionView>;
  resumeSession(id: string): Promise<SessionView>;
  cancelDelegation(id: string): Promise<void>;
  settleSession(id: string, settled: boolean, cascadeChildren?: boolean): Promise<SessionView>;
  requestSettleSession(id: string): Promise<'confirmed' | 'prompted'>;
  requestDeleteSession(id: string): void;
}

/** A menu row that performs an action (excluding separators). */
export type SessionMenuAction = Exclude<MenuEntry, 'separator'>;

function runAndToast(
  work: Promise<unknown>,
  okMessage: string,
  failLabel: string,
  toaster: SessionActionToaster,
): void {
  void work
    .then(() => {
      toaster.show(okMessage);
    })
    .catch((err: unknown) => {
      toaster.show(err instanceof Error ? err.message : failLabel);
    });
}

export function runSessionStop(store: SessionActionStore, sessionId: string, toaster: SessionActionToaster): void {
  runAndToast(store.killSession(sessionId), 'Terminal stopped', 'Stop failed', toaster);
}

export function runSessionResume(store: SessionActionStore, sessionId: string, toaster: SessionActionToaster): void {
  runAndToast(store.resumeSession(sessionId), 'Session resumed', 'Resume failed', toaster);
}

export function runSessionCancel(store: SessionActionStore, sessionId: string, toaster: SessionActionToaster): void {
  runAndToast(store.cancelDelegation(sessionId), 'Delegation cancelled', 'Cancel failed', toaster);
}

export function runSessionReopen(store: SessionActionStore, sessionId: string, toaster: SessionActionToaster): void {
  runAndToast(store.settleSession(sessionId, false), 'Session reopened', 'Update failed', toaster);
}

/**
 * Settles a session. Only already-stopped sessions offer an Undo toast action, because settling a live
 * session immediately terminates its PTY and companion terminals.
 */
export function runSessionSettle(store: SessionActionStore, session: SessionView, toaster: SessionActionToaster): void {
  const wasLive = session.pty_alive;
  const sessionId = session.id;
  void store
    .requestSettleSession(sessionId)
    .then((res) => {
      if (res !== 'confirmed') return;
      if (wasLive) {
        toaster.show('Session settled');
        return;
      }
      toaster.show('Session settled', {
        label: 'Undo',
        act: () => {
          runSessionReopen(store, sessionId, toaster);
        },
      });
    })
    .catch((err: unknown) => {
      toaster.show(err instanceof Error ? err.message : 'Update failed');
    });
}

function lifecycleEntry(
  store: SessionActionStore,
  session: SessionView,
  toaster: SessionActionToaster,
): SessionMenuAction {
  if (session.pty_alive) {
    return {
      label: 'Stop terminal',
      icon: 'stop',
      act: () => {
        runSessionStop(store, session.id, toaster);
      },
    };
  }
  return {
    label: 'Resume in terminal',
    icon: 'play',
    act: () => {
      runSessionResume(store, session.id, toaster);
    },
  };
}

function cancelDelegationEntry(
  store: SessionActionStore,
  session: SessionView,
  toaster: SessionActionToaster,
): SessionMenuAction | null {
  const state = session.delegation?.state;
  if (session.kind !== 'delegated' || (state !== 'running' && state !== 'queued')) return null;
  return {
    label: 'Cancel delegation',
    icon: 'stop',
    danger: true,
    act: () => {
      runSessionCancel(store, session.id, toaster);
    },
  };
}

function settleEntry(
  store: SessionActionStore,
  session: SessionView,
  toaster: SessionActionToaster,
  verbose: boolean,
): SessionMenuAction | null {
  const parent = session.parent_session_id === null ? undefined : store.sessionById.get(session.parent_session_id);
  const action = settleActionFor(session, parent);
  if (action === 'settle') {
    return {
      label: verbose ? 'Settle session' : 'Settle',
      icon: 'check',
      act: () => {
        runSessionSettle(store, session, toaster);
      },
    };
  }
  if (action === 'reopen') {
    return {
      label: verbose ? 'Reopen session' : 'Reopen',
      icon: 'refresh',
      act: () => {
        runSessionReopen(store, session.id, toaster);
      },
    };
  }
  return null;
}

/** Lifecycle entries (Stop/Resume, Cancel delegation, Settle/Reopen) shared by menus and the command palette. */
export function buildSessionLifecycleMenuEntries(
  store: SessionActionStore,
  session: SessionView,
  toaster: SessionActionToaster,
  options?: { readonly verboseSettle?: boolean },
): readonly SessionMenuAction[] {
  const entries: SessionMenuAction[] = [lifecycleEntry(store, session, toaster)];
  const cancel = cancelDelegationEntry(store, session, toaster);
  if (cancel !== null) entries.push(cancel);
  const settle = settleEntry(store, session, toaster, options?.verboseSettle === true);
  if (settle !== null) entries.push(settle);
  return entries;
}

/** Full overflow menu entries for an active session header (Stop/Resume, Cancel, Rename, Settle/Reopen, Delete). */
export function buildSessionOverflowEntries(
  store: SessionActionStore,
  session: SessionView,
  toaster: SessionActionToaster,
  onRename: () => void,
): readonly MenuEntry[] {
  const lifecycle = buildSessionLifecycleMenuEntries(store, session, toaster);
  const settleIdx = lifecycle.findIndex((entry) => entry.label === 'Settle' || entry.label === 'Reopen');
  const beforeRename = settleIdx === -1 ? lifecycle : lifecycle.slice(0, settleIdx);
  const afterRename = settleIdx === -1 ? [] : lifecycle.slice(settleIdx);
  return [
    ...beforeRename,
    { label: 'Rename', icon: 'tag', act: onRename },
    ...afterRename,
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
