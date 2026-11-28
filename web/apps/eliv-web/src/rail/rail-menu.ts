/* oxlint-disable prefer-readonly-parameter-types -- binds live WorkbenchStore and Toaster callbacks */
import type { MenuEntry, Toaster } from 'veil-ui';
import { settleActionFor, type ProjectRecord, type SessionView, type WorkbenchStore } from '$core';

function runAndToast(work: Promise<unknown>, okMessage: string, failLabel: string, toaster: Toaster): void {
  void work
    .then(() => {
      toaster.show(okMessage);
    })
    .catch((err: unknown) => {
      toaster.show(err instanceof Error ? err.message : failLabel);
    });
}

function setupProfileEntries(
  store: WorkbenchStore,
  projectId: string,
  toaster: Toaster,
  needsSetup: readonly (typeof store.profiles)[number][],
): MenuEntry[] {
  return needsSetup.map((profile) => {
    const status = store.providerStatusForProject(projectId, profile.harness);
    const verb = status?.stale === true ? 'Sync' : 'Enable';
    return {
      label: `${verb} ${profile.label} for project`,
      icon: 'sliders',
      shortcut: 'project',
      act: () => {
        store.openSettings('projects', projectId);
        toaster.show(status?.detail ?? `Enable ${profile.label} hooks for this project`);
      },
    };
  });
}

export function profileMenuEntries(store: WorkbenchStore, projectId: string, toaster: Toaster): readonly MenuEntry[] {
  const ready = store.profiles.filter((profile) => store.isProfileReadyForProject(projectId, profile));
  const needsSetup = store.profiles.filter(
    (profile) => profile.available && !store.isProfileReadyForProject(projectId, profile),
  );
  const missing = store.profiles.filter((profile) => !profile.available);

  const entries: MenuEntry[] = ready.map((profile) => ({
    label: profile.label,
    icon: 'terminal',
    shortcut: profile.name,
    act: () => {
      void store.createSession({ project_id: projectId, profile: profile.name }).catch((err: unknown) => {
        toaster.show(err instanceof Error ? err.message : 'Failed to start session');
      });
    },
  }));

  if (needsSetup.length > 0) {
    if (entries.length > 0) entries.push('separator');
    entries.push(...setupProfileEntries(store, projectId, toaster, needsSetup));
  }

  if (missing.length > 0) {
    if (entries.length > 0) entries.push('separator');
    for (const profile of missing) {
      entries.push({ label: profile.label, icon: 'terminal', shortcut: 'missing', disabled: true, act: () => {} });
    }
  }

  if (store.profiles.some((profile) => profile.supports_import)) {
    if (entries.length > 0) entries.push('separator');
    entries.push({
      label: 'Import sessions…',
      icon: 'download',
      act: () => {
        store.openImportSessions(projectId);
      },
    });
  }

  return entries;
}

export function runSessionStop(store: WorkbenchStore, sessionId: string, toaster: Toaster): void {
  runAndToast(store.killSession(sessionId), 'Terminal stopped', 'Stop failed', toaster);
}

export function runSessionResume(store: WorkbenchStore, sessionId: string, toaster: Toaster): void {
  runAndToast(store.resumeSession(sessionId), 'Session resumed', 'Resume failed', toaster);
}

export function runSessionCancel(store: WorkbenchStore, sessionId: string, toaster: Toaster): void {
  runAndToast(store.cancelDelegation(sessionId), 'Delegation cancelled', 'Cancel failed', toaster);
}

export function runSessionReopen(store: WorkbenchStore, sessionId: string, toaster: Toaster): void {
  runAndToast(store.settleSession(sessionId, false), 'Session reopened', 'Update failed', toaster);
}

export function runSessionSettle(store: WorkbenchStore, sessionId: string, toaster: Toaster): void {
  runRequest(store.requestSettleSession(sessionId), 'Session settled', 'Update failed', toaster);
}

function sessionLifecycleEntries(store: WorkbenchStore, session: SessionView, toaster: Toaster): MenuEntry[] {
  if (session.pty_alive) {
    return [
      {
        label: 'Stop terminal',
        icon: 'stop',
        act: () => {
          runSessionStop(store, session.id, toaster);
        },
      },
    ];
  }
  return [
    {
      label: 'Resume in terminal',
      icon: 'play',
      act: () => {
        runSessionResume(store, session.id, toaster);
      },
    },
  ];
}

/** Like `runAndToast`, but only toasts when the action ran without opening a confirmation dialog. */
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

function sessionSettleEntries(store: WorkbenchStore, session: SessionView, toaster: Toaster): MenuEntry[] {
  const parent = session.parent_session_id === null ? undefined : store.sessionById.get(session.parent_session_id);
  const action = settleActionFor(session, parent);
  if (action === null) return [];
  if (action === 'reopen') {
    return [
      {
        label: 'Reopen',
        icon: 'play',
        act: () => {
          runSessionReopen(store, session.id, toaster);
        },
      },
    ];
  }
  return [
    {
      label: 'Settle',
      icon: 'check',
      act: () => {
        runSessionSettle(store, session.id, toaster);
      },
    },
  ];
}

function sessionCancelDelegationEntry(store: WorkbenchStore, session: SessionView, toaster: Toaster): MenuEntry[] {
  const state = session.delegation?.state;
  if (session.kind !== 'delegated' || (state !== 'running' && state !== 'queued')) return [];
  return [
    {
      label: 'Cancel delegation',
      icon: 'stop',
      danger: true,
      act: () => {
        runSessionCancel(store, session.id, toaster);
      },
    },
  ];
}

export function sessionMenuEntries(
  store: WorkbenchStore,
  session: SessionView,
  toaster: Toaster,
  onRename: () => void,
): readonly MenuEntry[] {
  return [
    {
      label: session.pty_alive ? 'Open terminal' : 'Open transcript',
      icon: session.pty_alive ? 'terminal' : 'book',
      act: () => {
        store.selectSession(session.id);
      },
    },
    ...sessionLifecycleEntries(store, session, toaster),
    ...sessionCancelDelegationEntry(store, session, toaster),
    { label: 'Rename', icon: 'tag', act: onRename },
    ...sessionSettleEntries(store, session, toaster),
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

export function projectMenuEntries(store: WorkbenchStore, project: ProjectRecord): readonly MenuEntry[] {
  return [
    {
      label: 'Project settings',
      icon: 'sliders',
      act: () => {
        store.openSettings('projects', project.id);
      },
    },
    {
      label: 'Import sessions…',
      icon: 'download',
      act: () => {
        store.openImportSessions(project.id);
      },
    },
  ];
}
