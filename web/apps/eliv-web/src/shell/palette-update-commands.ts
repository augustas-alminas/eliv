/* oxlint-disable prefer-readonly-parameter-types -- binds live WorkbenchStore callbacks */
import type { PaletteCommand } from 'veil-ui';
import { desktopUpdates, isDesktopHost, type WorkbenchStore } from '$core';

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
