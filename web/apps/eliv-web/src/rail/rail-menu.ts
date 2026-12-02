/* oxlint-disable prefer-readonly-parameter-types -- binds live WorkbenchStore and Toaster callbacks */
import type { MenuEntry, Toaster } from 'veil-ui';
import { buildSessionOverflowEntries, type ProjectRecord, type SessionView, type WorkbenchStore } from '$core';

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
    ...buildSessionOverflowEntries(store, session, toaster, onRename),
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
