/* oxlint-disable prefer-readonly-parameter-types -- binds live WorkbenchStore callbacks */
import type { PaletteCommand, Toaster } from 'veil-ui';
import {
  deduplicatedUpdatableBinaries,
  desktopUpdates,
  harnessDisplayName,
  isDesktopHost,
  type WorkbenchStore,
} from '$core';

/** Profile CLI update actions surfaced in the command palette, deduplicated by resolved binary. */
export function profileUpdateCommands(store: WorkbenchStore, toaster: Toaster): readonly PaletteCommand[] {
  return deduplicatedUpdatableBinaries(store.profiles).map((group) => {
    const title = harnessDisplayName(group.harness, group.primaryProfile.label);
    const verSuffix = group.version === undefined ? '' : ` (v${group.version})`;
    const active = store.profileUpdates.runningForProfile(group.primaryProfile);
    const words = [
      'update',
      'upgrade',
      'cli',
      'version',
      group.harness,
      ...group.profiles.flatMap((p) => [p.name, p.label]),
    ];
    return {
      id: `profile:update:${group.key}`,
      label: active === undefined ? `Check for ${title} updates${verSuffix}…` : `View ${title} update…`,
      group: 'Profiles',
      icon: 'arrow-up',
      words,
      act: () => {
        if (active !== undefined) {
          store.profileUpdates.openRun(active.run_id);
          return;
        }
        void store.profileUpdates.start(group.primaryProfile.name).catch((err: unknown) => {
          toaster.show(err instanceof Error ? err.message : `Could not start ${title} update`);
        });
      },
    };
  });
}

/** Desktop updater actions surfaced in the command palette when running inside `eliv-desktop`. */
export function desktopUpdateCommands(store: WorkbenchStore): readonly PaletteCommand[] {
  if (!isDesktopHost()) return [];
  const group = 'Go to';
  const out: PaletteCommand[] = [];
  if (desktopUpdates.isReady && desktopUpdates.availableVersion !== null) {
    out.push({
      id: 'app:apply-update',
      label: `Restart to update (v${desktopUpdates.availableVersion})…`,
      group,
      icon: 'arrow-up',
      words: ['update', 'upgrade', 'restart', 'install', 'release'],
      act: () => {
        if (!desktopUpdates.openPopover()) store.openSettings('general');
      },
    });
  } else if (desktopUpdates.hasUpdate && desktopUpdates.availableVersion !== null) {
    out.push({
      id: 'app:view-update',
      label: `View update (v${desktopUpdates.availableVersion})…`,
      group,
      icon: 'download',
      words: ['update', 'upgrade', 'download', 'release'],
      act: () => {
        if (!desktopUpdates.openPopover()) store.openSettings('general');
      },
    });
  }
  out.push({
    id: 'app:check-updates',
    label: 'Check for updates',
    group,
    icon: 'refresh',
    words: ['update', 'upgrade', 'version', 'release'],
    act: () => {
      store.openSettings('general');
      void desktopUpdates.check(false, store.termPrefs.autoDownloadUpdates);
    },
  });
  return out;
}
