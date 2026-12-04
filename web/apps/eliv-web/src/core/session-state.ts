import type { SessionUiServerPatch, SessionUiServerState } from './preferences-types';
import { omitKey } from './store-helpers';
import type { DiffMode, SessionDisplayMode, WorkspaceTab } from './types';
import { parseOpenTabs } from './workspace-tabs';

export {
  closeFileTabPatch,
  diffTabId,
  formatWorkspaceTabLabels,
  openDiffTabPatch,
  openFileTabPatch,
  openTerminalTabPatch,
  pinPreviewTabPatch,
  pruneDeadTerminalTabsPatch,
  resolveActiveTab,
  resolveOpenFiles,
  resolveOpenTabs,
  terminalTabId,
  type OpenTerminalTabInput,
} from './workspace-tabs';

export interface SessionUiState {
  readonly previewOpen: boolean;
  readonly previewWide: boolean;
  readonly previewWidth?: number;
  readonly treeRoot?: string | null;
  readonly mode?: SessionDisplayMode;
  readonly changesMode?: DiffMode;
  readonly activeTabId?: string | null;
  readonly openTabs?: readonly WorkspaceTab[];
  readonly activeFile?: string | null;
  readonly activeLine?: number | null;
  readonly openFiles?: readonly string[];
  readonly touchedAt: number;
}

export type SessionUiMap = Readonly<Record<string, SessionUiState>>;

export interface SessionUiPatch {
  readonly previewOpen?: boolean;
  readonly previewWide?: boolean;
  readonly previewWidth?: number;
  readonly treeRoot?: string | null;
  readonly mode?: SessionDisplayMode;
  readonly changesMode?: DiffMode;
  readonly activeTabId?: string | null;
  readonly openTabs?: readonly WorkspaceTab[];
}

export interface OpenDiffTabInput {
  readonly repoRoot: string;
  readonly repoLabel: string;
  readonly relPath: string;
  readonly filePath: string;
  readonly mode: DiffMode;
  readonly baseRef: string | null;
  readonly preview?: boolean;
}

const DEFAULT_STATE: SessionUiState = {
  previewOpen: false,
  previewWide: false,
  touchedAt: 0,
};

export function sessionUiFromServer(raw: SessionUiServerState): SessionUiState {
  const openTabs = parseOpenTabs(raw.open_tabs);
  const mode = raw.mode === 'terminal' || raw.mode === 'transcript' ? raw.mode : undefined;
  const changesMode = raw.changes_mode === 'working' || raw.changes_mode === 'branch' ? raw.changes_mode : undefined;
  return {
    previewOpen: raw.preview_open,
    previewWide: raw.preview_wide,
    ...(typeof raw.preview_width === 'number' ? { previewWidth: raw.preview_width } : {}),
    ...(raw.tree_root === undefined ? {} : { treeRoot: raw.tree_root }),
    ...(mode === undefined ? {} : { mode }),
    ...(changesMode === undefined ? {} : { changesMode }),
    ...(raw.active_tab_id === undefined ? {} : { activeTabId: raw.active_tab_id }),
    ...(openTabs === undefined ? {} : { openTabs }),
    touchedAt: raw.touched_at,
  };
}

export function sessionUiMapFromServer(raw: Readonly<Record<string, SessionUiServerState>> | undefined): SessionUiMap {
  if (raw === undefined) return {};
  const out: Record<string, SessionUiState> = {};
  for (const [id, entry] of Object.entries(raw)) out[id] = sessionUiFromServer(entry);
  return out;
}

export function sessionUiPatchToServer(patch: SessionUiPatch): SessionUiServerPatch {
  return {
    ...(patch.previewOpen === undefined ? {} : { preview_open: patch.previewOpen }),
    ...(patch.previewWide === undefined ? {} : { preview_wide: patch.previewWide }),
    ...(patch.previewWidth === undefined ? {} : { preview_width: patch.previewWidth }),
    ...(patch.treeRoot === undefined ? {} : { tree_root: patch.treeRoot }),
    ...(patch.mode === undefined ? {} : { mode: patch.mode }),
    ...(patch.changesMode === undefined ? {} : { changes_mode: patch.changesMode }),
    ...(patch.activeTabId === undefined ? {} : { active_tab_id: patch.activeTabId }),
    ...(patch.openTabs === undefined ? {} : { open_tabs: patch.openTabs }),
  };
}

export function patchSessionUi(map: SessionUiMap, sessionId: string, patch: SessionUiPatch): SessionUiMap {
  const prev = map[sessionId] ?? DEFAULT_STATE;
  const next: SessionUiState = { ...prev, ...patch, touchedAt: Date.now() };
  return { ...map, [sessionId]: next };
}

export function deleteSessionUi(map: SessionUiMap, sessionId: string): SessionUiMap {
  if (map[sessionId] === undefined) return map;
  return omitKey(map, sessionId);
}
