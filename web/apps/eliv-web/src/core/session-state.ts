import { normalizePathKey, omitKey } from './store-helpers';
import type { DiffMode, SessionDisplayMode, WorkspaceTab } from './types';
import { MAX_OPEN_TABS, parseOpenTabs } from './workspace-tabs';

const STORAGE_KEY = 'eliv.sessionUi';
const MAX_ENTRIES = 200;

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

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null;
}

function parseLegacyOpenFiles(raw: unknown): readonly string[] | undefined {
  if (!Array.isArray(raw)) return undefined;
  const seen = new Set<string>();
  const out: string[] = [];
  for (const item of raw) {
    if (typeof item !== 'string' || item.trim() === '') continue;
    const key = normalizePathKey(item);
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(item);
    if (out.length >= MAX_OPEN_TABS) break;
  }
  return out;
}

function optStr(raw: unknown): string | null | undefined {
  return typeof raw === 'string' ? raw : raw === null ? null : undefined;
}

function optNum(raw: unknown): number | null | undefined {
  return typeof raw === 'number' && Number.isFinite(raw) ? raw : raw === null ? null : undefined;
}

function parseOptionalFields(raw: Readonly<Record<string, unknown>>): Partial<SessionUiState> {
  const width = optNum(raw['previewWidth']);
  const mode = raw['mode'] === 'terminal' || raw['mode'] === 'transcript' ? raw['mode'] : undefined;
  const treeRoot = optStr(raw['treeRoot']);
  const activeTabId = optStr(raw['activeTabId']);
  const openTabs = parseOpenTabs(raw['openTabs']);
  const activeFile = optStr(raw['activeFile']);
  const activeLine = optNum(raw['activeLine']);
  const openFiles = parseLegacyOpenFiles(raw['openFiles']);
  return {
    ...(typeof width === 'number' ? { previewWidth: width } : {}),
    ...(treeRoot === undefined ? {} : { treeRoot }),
    ...(mode === undefined ? {} : { mode }),
    ...(activeTabId === undefined ? {} : { activeTabId }),
    ...(openTabs === undefined ? {} : { openTabs }),
    ...(activeFile === undefined ? {} : { activeFile }),
    ...(activeLine === undefined ? {} : { activeLine }),
    ...(openFiles === undefined ? {} : { openFiles }),
  };
}

function parseEntry(raw: unknown): SessionUiState | null {
  if (!isRecord(raw)) return null;
  const previewOpen = raw['previewOpen'] === true;
  const previewWide = raw['previewWide'] === true;
  const touchedAt = typeof raw['touchedAt'] === 'number' && Number.isFinite(raw['touchedAt']) ? raw['touchedAt'] : 0;
  return { previewOpen, previewWide, ...parseOptionalFields(raw), touchedAt };
}

export function readSessionUiMap(): SessionUiMap {
  try {
    const raw = globalThis.localStorage.getItem(STORAGE_KEY);
    if (raw === null) return {};
    const parsed: unknown = JSON.parse(raw);
    if (!isRecord(parsed)) return {};
    const result: Record<string, SessionUiState> = {};
    for (const [id, value] of Object.entries(parsed)) {
      const entry = parseEntry(value);
      if (entry !== null) result[id] = entry;
    }
    return result;
  } catch {
    return {};
  }
}

export function writeSessionUiMap(map: SessionUiMap): void {
  try {
    const entries = Object.entries(map);
    const trimmed =
      entries.length <= MAX_ENTRIES
        ? map
        : Object.fromEntries(
            entries
              .toSorted(
                (a: readonly [string, SessionUiState], b: readonly [string, SessionUiState]) =>
                  b[1].touchedAt - a[1].touchedAt,
              )
              .slice(0, MAX_ENTRIES),
          );
    globalThis.localStorage.setItem(STORAGE_KEY, JSON.stringify(trimmed));
  } catch {
    // Storage unavailable.
  }
}

export function patchSessionUi(
  map: SessionUiMap,
  sessionId: string,
  patch: SessionUiPatch,
  persist = true,
): SessionUiMap {
  const prev = map[sessionId] ?? DEFAULT_STATE;
  const next: SessionUiState = { ...prev, ...patch, touchedAt: Date.now() };
  const updated: SessionUiMap = { ...map, [sessionId]: next };
  if (persist) writeSessionUiMap(updated);
  return updated;
}

export function deleteSessionUi(map: SessionUiMap, sessionId: string): SessionUiMap {
  if (map[sessionId] === undefined) return map;
  const next = omitKey(map, sessionId);
  writeSessionUiMap(next);
  return next;
}
