/* oxlint-disable typescript/prefer-readonly-parameter-types -- hydrates live WorkbenchStore state from server payloads */
import type { ApiClient } from './api';
import type { CacheWarningStore } from './cache-warnings.svelte';
import { PREVIEW_DEFAULT, RAIL_DEFAULT, SESSION_DEFAULT } from './layout';
import type {
  PreferencesServerEvent,
  PreferencesView,
  SessionUiServerState,
  WorkbenchState,
} from './preferences-types';
import type { SessionActivityStore } from './session-activity.svelte';
import {
  patchSessionUi,
  sessionUiFromServer,
  sessionUiMapFromServer,
  sessionUiPatchToServer,
  type SessionUiMap,
  type SessionUiPatch,
} from './session-state';
import {
  normalizeCollapsedSections,
  setCollapsedSection,
  toggleCollapsedSection,
  type SidebarSectionId,
} from './sidebar-sections';
import type { TerminalPrefsStore } from './terminal-prefs.svelte';
import type { BootstrapResponse, RailMode, ServerEvent } from './types';
import type { UnreadDoneStore } from './unread-done.svelte';

export interface PreferencesHost {
  readonly api: ApiClient;
  readonly termPrefs: TerminalPrefsStore;
  readonly cacheWarnings: CacheWarningStore;
  readonly unread: UnreadDoneStore;
  readonly activity: SessionActivityStore;
  selectedSessionId: string | null;
  railMode: RailMode;
  railWidth: number;
  railCustomized: boolean;
  railCollapsed: boolean;
  defaultPreviewWidth: number;
  previewRatio: number | null;
  fileTreeOpen: boolean;
  sessionSidebarOpen: boolean;
  sessionWidth: number;
  sessionCustomized: boolean;
  sidebarCollapsed: readonly SidebarSectionId[];
  sessionUi: SessionUiMap;
}

/** Connects preference, cache-warning, and attention stores to the daemon's Rust storage API. */
export function bindStorePersistence(host: PreferencesHost): void {
  const applyPrefs = (prefs: PreferencesView): void => {
    host.termPrefs.hydrate(prefs);
    host.cacheWarnings.hydrate(prefs);
  };
  const resyncPrefs = async (): Promise<void> => {
    try {
      applyPrefs(await host.api.prefs.getPreferences());
    } catch {
      // Next reconnect/bootstrap will resync.
    }
  };
  host.termPrefs.bindPersist(async (patch) => {
    try {
      applyPrefs(await host.api.prefs.patchPreferences(patch));
    } catch {
      await resyncPrefs();
    }
  });
  host.cacheWarnings.bindPersist({
    saveRule: async (harness, rule) => {
      try {
        applyPrefs(await host.api.prefs.patchPreferences({ cache_warnings: { [harness]: rule } }));
      } catch {
        await resyncPrefs();
      }
    },
    dismissSession: async (sessionId) => {
      try {
        await host.api.prefs.dismissCacheWarning(sessionId);
      } catch {
        // Ignore transient network errors.
      }
    },
  });
  host.unread.bindAck(async (sessionId) => {
    try {
      await host.api.prefs.ackSessionDone(sessionId);
    } catch {
      // Ignore transient network errors.
    }
  });
  host.activity.bindPersist(async (sessionId, mode) => {
    host.sessionUi = patchSessionUi(host.sessionUi, sessionId, { changesMode: mode });
    await host.api.prefs.patchSessionUiState(sessionId, { changes_mode: mode });
  });
}

export function applyWorkbenchStateSnapshot(host: PreferencesHost, wb: WorkbenchState): void {
  host.railMode = wb.rail_mode === 'grouped' ? 'grouped' : 'flat';
  if (typeof wb.rail_width === 'number') {
    host.railWidth = wb.rail_width;
    host.railCustomized = true;
  } else {
    host.railWidth = RAIL_DEFAULT;
    host.railCustomized = false;
  }
  host.railCollapsed = wb.rail_collapsed;
  host.defaultPreviewWidth = typeof wb.preview_width === 'number' ? wb.preview_width : PREVIEW_DEFAULT;
  host.previewRatio = typeof wb.preview_ratio === 'number' ? wb.preview_ratio : null;
  host.fileTreeOpen = wb.file_tree_open;
  host.sessionSidebarOpen =
    typeof wb.session_sidebar_open === 'boolean' ? wb.session_sidebar_open : globalThis.innerWidth >= 1280;
  if (typeof wb.session_width === 'number') {
    host.sessionWidth = wb.session_width;
    host.sessionCustomized = true;
  } else {
    host.sessionWidth = SESSION_DEFAULT;
    host.sessionCustomized = false;
  }
  host.sidebarCollapsed = normalizeCollapsedSections(wb.sidebar_collapsed);
}

export function hydrateBootstrapPreferences(host: PreferencesHost, data: BootstrapResponse): void {
  if (data.preferences === undefined) {
    host.termPrefs.seedDefaults(data.ui);
  } else {
    host.termPrefs.hydrate(data.preferences, data.model_catalog);
    host.cacheWarnings.hydrate(data.preferences);
  }
  if (data.workbench_state !== undefined) {
    applyWorkbenchStateSnapshot(host, data.workbench_state);
  }
  if (data.session_ui !== undefined) {
    host.sessionUi = sessionUiMapFromServer(data.session_ui);
    if (host.selectedSessionId !== null) {
      host.activity.syncMode(host.selectedSessionId, host.sessionUi[host.selectedSessionId]?.changesMode);
    }
  }
}

export function applyPreferencesEvent(host: PreferencesHost, event: ServerEvent): event is PreferencesServerEvent {
  if (event.type === 'preferences.updated') {
    host.termPrefs.hydrate(event.preferences);
    host.cacheWarnings.hydrate(event.preferences);
    return true;
  }
  if (event.type === 'ui_state.updated') {
    applyWorkbenchStateSnapshot(host, event.workbench_state);
    return true;
  }
  if (event.type === 'session.ui_state_updated') {
    const next: SessionUiServerState = event.state;
    const parsed = sessionUiFromServer(next);
    host.sessionUi = { ...host.sessionUi, [event.session_id]: parsed };
    host.activity.syncMode(event.session_id, parsed.changesMode);
    return true;
  }
  return false;
}

export function persistSessionUiPatch(api: ApiClient, sessionId: string, patch: SessionUiPatch): void {
  const payload = sessionUiPatchToServer(patch);
  if (Object.keys(payload).length === 0) return;
  void api.prefs.patchSessionUiState(sessionId, payload).catch(() => {
    // Next session interaction or reconnect will resync.
  });
}

export function commitSessionPreviewUi(api: ApiClient, sessionUi: SessionUiMap, sessionId: string): void {
  const entry = sessionUi[sessionId];
  if (entry === undefined) return;
  persistSessionUiPatch(api, sessionId, {
    ...(entry.previewWidth === undefined ? {} : { previewWidth: entry.previewWidth }),
    previewWide: entry.previewWide,
  });
}

export function toggleSidebarSectionIn(host: PreferencesHost, id: SidebarSectionId): void {
  host.sidebarCollapsed = toggleCollapsedSection(host.sidebarCollapsed, id);
  void host.api.prefs.patchUiState({ sidebar_collapsed: host.sidebarCollapsed }).catch(() => {});
}

export function expandSidebarSectionIn(host: PreferencesHost, id: SidebarSectionId): void {
  const next = setCollapsedSection(host.sidebarCollapsed, id, false);
  if (next === host.sidebarCollapsed) return;
  host.sidebarCollapsed = next;
  void host.api.prefs.patchUiState({ sidebar_collapsed: next }).catch(() => {});
}
