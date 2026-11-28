/* oxlint-disable prefer-readonly-parameter-types -- binds live WorkbenchStore and Toaster callbacks */
import type { MenuEntry, Toaster } from 'veil-ui';
import { settleActionFor, type SessionView, type WorkbenchStore } from '$core';

/** A menu row that acts, as opposed to a separator. */
type MenuAction = Exclude<MenuEntry, 'separator'>;

function runAndToast(work: Promise<unknown>, okMessage: string, failLabel: string, toaster: Toaster): void {
  void work
    .then(() => {
      toaster.show(okMessage);
    })
    .catch((err: unknown) => {
      toaster.show(err instanceof Error ? err.message : failLabel);
    });
}

function runRequest(
  work: Promise<'confirmed' | 'prompted'>,
  okMessage: string,
  failLabel: string,
  toaster: Toaster,
): void {
  void work
    .then((res) => {
      if (res === 'confirmed') toaster.show(okMessage);
    })
    .catch((err: unknown) => {
      toaster.show(err instanceof Error ? err.message : failLabel);
    });
}

function lifecycleEntry(store: WorkbenchStore, session: SessionView, toaster: Toaster): MenuAction {
  if (session.pty_alive) {
    return {
      label: 'Stop terminal',
      icon: 'stop',
      act: () => {
        runAndToast(store.killSession(session.id), 'Terminal stopped', 'Stop failed', toaster);
      },
    };
  }
  return {
    label: 'Resume in terminal',
    icon: 'play',
    act: () => {
      runAndToast(store.resumeSession(session.id), 'Session resumed', 'Resume failed', toaster);
    },
  };
}

function delegationCancelEntry(store: WorkbenchStore, session: SessionView, toaster: Toaster): MenuAction | null {
  const delState = session.delegation?.state;
  if (session.kind !== 'delegated' || (delState !== 'running' && delState !== 'queued')) return null;
  return {
    label: 'Cancel delegation',
    icon: 'stop',
    danger: true,
    act: () => {
      runAndToast(store.cancelDelegation(session.id), 'Delegation cancelled', 'Cancel failed', toaster);
    },
  };
}

function settleEntry(store: WorkbenchStore, session: SessionView, toaster: Toaster): MenuAction | null {
  const parent = session.parent_session_id === null ? undefined : store.sessionById.get(session.parent_session_id);
  const action = settleActionFor(session, parent);
  if (action === 'settle') {
    return {
      label: 'Settle session',
      icon: 'check',
      act: () => {
        runRequest(store.requestSettleSession(session.id), 'Session settled', 'Settle failed', toaster);
      },
    };
  }
  if (action === 'reopen') {
    return {
      label: 'Reopen session',
      icon: 'play',
      act: () => {
        runAndToast(store.settleSession(session.id, false), 'Session reopened', 'Reopen failed', toaster);
      },
    };
  }
  return null;
}

/**
 * The session's lifecycle actions (stop or resume, cancel a delegation, settle or reopen), used by the command
 * palette so lifecycle actions follow the same rules as the rail menus.
 */
export function buildSessionLifecycleEntries(
  store: WorkbenchStore,
  session: SessionView,
  toaster: Toaster,
): readonly MenuAction[] {
  const entries: MenuAction[] = [lifecycleEntry(store, session, toaster)];
  const cancel = delegationCancelEntry(store, session, toaster);
  if (cancel !== null) entries.push(cancel);
  const settle = settleEntry(store, session, toaster);
  if (settle !== null) entries.push(settle);
  return entries;
}
