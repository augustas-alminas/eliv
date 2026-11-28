import { pathBaseName, pathParentDir } from './markdown-helpers';
import { normalizePathKey } from './store-helpers';
import type { DiffMode, DiffWorkspaceTab, FileWorkspaceTab, TerminalWorkspaceTab, WorkspaceTab } from './types';
import type { OpenDiffTabInput, SessionUiPatch, SessionUiState } from './session-state';

export const MAX_OPEN_TABS = 12;

export interface OpenTerminalTabInput {
  readonly ptyId: string;
  readonly title: string;
  readonly cwd: string;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null;
}

export function diffTabId(repoRoot: string, relPath: string): string {
  return `diff:${normalizePathKey(repoRoot)}|${normalizePathKey(relPath)}`;
}

export function terminalTabId(ptyId: string): string {
  return `term:${ptyId}`;
}

export function parseTab(raw: unknown): WorkspaceTab | null {
  if (!isRecord(raw)) return null;
  if (raw['kind'] === 'file' && typeof raw['path'] === 'string' && raw['path'].trim() !== '') {
    const line = typeof raw['line'] === 'number' && Number.isFinite(raw['line']) ? raw['line'] : null;
    const baseFile = typeof raw['baseFile'] === 'string' ? raw['baseFile'] : null;
    return {
      kind: 'file',
      id: typeof raw['id'] === 'string' && raw['id'] !== '' ? raw['id'] : raw['path'],
      path: raw['path'],
      line,
      ...(baseFile === null ? {} : { baseFile }),
      ...(raw['preview'] === true ? { preview: true } : {}),
    };
  }
  if (
    raw['kind'] === 'diff' &&
    typeof raw['repoRoot'] === 'string' &&
    typeof raw['relPath'] === 'string' &&
    typeof raw['filePath'] === 'string'
  ) {
    const mode: DiffMode = raw['mode'] === 'branch' ? 'branch' : 'working';
    const baseRef = typeof raw['baseRef'] === 'string' ? raw['baseRef'] : null;
    const repoLabel = typeof raw['repoLabel'] === 'string' ? raw['repoLabel'] : pathBaseName(raw['repoRoot']);
    return {
      kind: 'diff',
      id: diffTabId(raw['repoRoot'], raw['relPath']),
      repoRoot: raw['repoRoot'],
      repoLabel,
      relPath: raw['relPath'],
      filePath: raw['filePath'],
      mode,
      baseRef,
      ...(raw['preview'] === true ? { preview: true } : {}),
    };
  }
  if (raw['kind'] === 'terminal' && typeof raw['ptyId'] === 'string' && raw['ptyId'].trim() !== '') {
    const cwd = typeof raw['cwd'] === 'string' ? raw['cwd'] : '';
    const title = typeof raw['title'] === 'string' && raw['title'].trim() !== '' ? raw['title'] : 'Shell';
    return {
      kind: 'terminal',
      id: terminalTabId(raw['ptyId']),
      ptyId: raw['ptyId'],
      title,
      cwd,
    };
  }
  return null;
}

export function parseOpenTabs(raw: unknown): readonly WorkspaceTab[] | undefined {
  if (!Array.isArray(raw)) return undefined;
  const seen = new Set<string>();
  const out: WorkspaceTab[] = [];
  for (const item of raw) {
    const parsed = parseTab(item);
    if (parsed === null || seen.has(parsed.id)) continue;
    seen.add(parsed.id);
    out.push(parsed);
    if (out.length >= MAX_OPEN_TABS) break;
  }
  return out;
}

/** Resolves open workspace tabs, seamlessly migrating legacy `openFiles`/`activeFile` entries. */
export function resolveOpenTabs(ui: SessionUiState | undefined): readonly WorkspaceTab[] {
  if (ui === undefined) return [];
  if (ui.openTabs !== undefined) return ui.openTabs;
  const legacy = ui.openFiles ?? (typeof ui.activeFile === 'string' && ui.activeFile !== '' ? [ui.activeFile] : []);
  return legacy.map((path): FileWorkspaceTab => ({
    kind: 'file',
    id: path,
    path,
    line: ui.activeFile === path ? (ui.activeLine ?? null) : null,
  }));
}

/** Resolves the active workspace tab, falling back cleanly if the stored tab id no longer exists. */
export function resolveActiveTab(ui: SessionUiState | undefined): WorkspaceTab | null {
  const tabs = resolveOpenTabs(ui);
  if (tabs.length === 0) return null;
  const targetId = ui?.activeTabId ?? ui?.activeFile ?? null;
  if (targetId !== null) {
    const found = tabs.find((tab) => tab.id === targetId || (tab.kind === 'file' && pathsMatch(tab.path, targetId)));
    if (found !== undefined) return found;
  }
  return tabs.at(-1) ?? null;
}

export function resolveOpenFiles(ui: SessionUiState | undefined): readonly string[] {
  return resolveOpenTabs(ui)
    .filter((tab): tab is FileWorkspaceTab => tab.kind === 'file')
    .map((tab) => tab.path);
}

function pathsMatch(a: string, b: string): boolean {
  const ka = normalizePathKey(a).replace(/^(?:~\/|\.\/)+/u, '');
  const kb = normalizePathKey(b).replace(/^(?:~\/|\.\/)+/u, '');
  return ka === kb || ka.endsWith(`/${kb}`) || kb.endsWith(`/${ka}`);
}

function insertOrReplacePreview(
  current: readonly WorkspaceTab[],
  nextTab: WorkspaceTab,
  preview: boolean,
): readonly WorkspaceTab[] {
  if (preview) {
    const previewIdx = current.findIndex((tab) => tab.preview === true);
    if (previewIdx !== -1) {
      return current.map((tab, idx) => (idx === previewIdx ? nextTab : tab));
    }
  }
  return [...current, nextTab].slice(-MAX_OPEN_TABS);
}

/** Opens or focuses a file tab, replacing any transient preview tab in place when `preview` is true. */
export function openFileTabPatch(
  ui: SessionUiState | undefined,
  path: string,
  line: number | null,
  baseFile?: string | null,
  preview = false,
): SessionUiPatch {
  const current = resolveOpenTabs(ui);
  const matchIdx = current.findIndex((tab) => tab.kind === 'file' && pathsMatch(tab.path, path));
  if (matchIdx !== -1) {
    const existing = current[matchIdx];
    const existingPath = existing?.kind === 'file' ? existing.path : path;
    const canonical = path.length > existingPath.length ? path : existingPath;
    const keepPreview = existing?.preview === true && preview;
    const updated: FileWorkspaceTab = {
      kind: 'file',
      id: canonical,
      path: canonical,
      line,
      ...(baseFile === undefined || baseFile === null ? {} : { baseFile }),
      ...(keepPreview ? { preview: true } : {}),
    };
    return {
      previewOpen: true,
      activeTabId: updated.id,
      openTabs: current.map((tab, idx) => (idx === matchIdx ? updated : tab)),
    };
  }
  const created: FileWorkspaceTab = {
    kind: 'file',
    id: path,
    path,
    line,
    ...(baseFile === undefined || baseFile === null ? {} : { baseFile }),
    ...(preview ? { preview: true } : {}),
  };
  return {
    previewOpen: true,
    activeTabId: created.id,
    openTabs: insertOrReplacePreview(current, created, preview),
  };
}

/** Opens or updates a diff tab for `(repoRoot, relPath)`, reusing the transient preview slot when `preview` is true. */
export function openDiffTabPatch(ui: SessionUiState | undefined, input: OpenDiffTabInput): SessionUiPatch {
  const current = resolveOpenTabs(ui);
  const id = diffTabId(input.repoRoot, input.relPath);
  const preview = input.preview === true;
  const matchIdx = current.findIndex((tab) => tab.id === id);
  const keepPreview = matchIdx === -1 ? preview : current[matchIdx]?.preview === true && preview;
  const nextTab: DiffWorkspaceTab = {
    kind: 'diff',
    id,
    repoRoot: input.repoRoot,
    repoLabel: input.repoLabel,
    relPath: input.relPath,
    filePath: input.filePath,
    mode: input.mode,
    baseRef: input.baseRef,
    ...(keepPreview ? { preview: true } : {}),
  };
  if (matchIdx === -1) {
    return { previewOpen: true, activeTabId: id, openTabs: insertOrReplacePreview(current, nextTab, preview) };
  }
  return {
    previewOpen: true,
    activeTabId: id,
    openTabs: current.map((tab, idx) => (idx === matchIdx ? nextTab : tab)),
  };
}

/** Opens a companion shell terminal tab, optionally collapsing the docked file tree for maximum terminal width. */
export function openTerminalTabPatch(ui: SessionUiState | undefined, input: OpenTerminalTabInput): SessionUiPatch {
  const current = resolveOpenTabs(ui);
  const id = terminalTabId(input.ptyId);
  const created: TerminalWorkspaceTab = {
    kind: 'terminal',
    id,
    ptyId: input.ptyId,
    title: input.title,
    cwd: input.cwd,
  };
  const matchIdx = current.findIndex((tab) => tab.id === id);
  const nextTabs =
    matchIdx === -1
      ? [...current, created].slice(-MAX_OPEN_TABS)
      : current.map((tab, idx) => (idx === matchIdx ? created : tab));
  return {
    previewOpen: true,
    activeTabId: id,
    openTabs: nextTabs,
  };
}

/** Promotes a transient preview tab to a permanent tab (no-op if already pinned). */
export function pinPreviewTabPatch(ui: SessionUiState | undefined, tabId: string): SessionUiPatch | null {
  const current = resolveOpenTabs(ui);
  if (current.find((tab) => tab.id === tabId)?.preview !== true) return null;
  return {
    openTabs: current.map((tab): WorkspaceTab => {
      if (tab.id !== tabId) return tab;
      const { preview: _p, ...pinned } = tab;
      return pinned;
    }),
  };
}

/** Closes a workspace tab (file, diff, or terminal), selecting a neighbor or revealing the File Tree when empty. */
export function closeFileTabPatch(ui: SessionUiState | undefined, tabIdOrPath: string): SessionUiPatch {
  const current = resolveOpenTabs(ui);
  const idx = current.findIndex(
    (tab) => tab.id === tabIdOrPath || (tab.kind === 'file' && pathsMatch(tab.path, tabIdOrPath)),
  );
  if (idx === -1) return {};

  const removed = current[idx];
  const nextTabs = current.filter((_, i) => i !== idx);
  const active = resolveActiveTab(ui);
  const closingActive = active !== null && removed !== undefined && active.id === removed.id;
  if (!closingActive) return { openTabs: nextTabs };

  const fallback = nextTabs[Math.min(idx, nextTabs.length - 1)] ?? null;
  if (fallback === null) {
    return { openTabs: [], activeTabId: null };
  }
  return { openTabs: nextTabs, activeTabId: fallback.id };
}

/** Drops stale persisted terminal tabs whose companion PTY no longer exists in the running daemon. */
export function pruneDeadTerminalTabsPatch(
  ui: SessionUiState | undefined,
  livePtyIds: readonly string[],
): SessionUiPatch | null {
  const liveSet = new Set(livePtyIds);
  const current = resolveOpenTabs(ui);
  const nextTabs = current.filter((tab) => tab.kind !== 'terminal' || liveSet.has(tab.ptyId));
  if (nextTabs.length === current.length) return null;
  const active = resolveActiveTab(ui);
  const activeStillPresent = active !== null && nextTabs.some((tab) => tab.id === active.id);
  if (activeStillPresent) return { openTabs: nextTabs };
  const fallback = nextTabs.at(-1) ?? null;
  if (fallback === null) {
    return { openTabs: [], activeTabId: null, previewOpen: false };
  }
  return { openTabs: nextTabs, activeTabId: fallback.id };
}

function tabLabelKey(tab: WorkspaceTab): string {
  if (tab.kind === 'terminal') return `terminal:${tab.title.toLowerCase()}`;
  const raw = tab.kind === 'file' ? tab.path : tab.relPath;
  return `${tab.kind}:${pathBaseName(raw).toLowerCase()}`;
}

/** Formats concise unique labels for open file, diff, and terminal tabs. */
export function formatWorkspaceTabLabels(tabs: readonly WorkspaceTab[]): ReadonlyMap<string, string> {
  const counts = new Map<string, number>();
  for (const tab of tabs) {
    const key = tabLabelKey(tab);
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  const seenTerm = new Map<string, number>();
  const labels = new Map<string, string>();
  for (const tab of tabs) {
    const key = tabLabelKey(tab);
    const duplicate = (counts.get(key) ?? 0) > 1;
    if (tab.kind === 'terminal') {
      const n = (seenTerm.get(key) ?? 0) + 1;
      seenTerm.set(key, n);
      labels.set(tab.id, duplicate && n > 1 ? `${tab.title} (${String(n)})` : tab.title);
      continue;
    }
    const raw = tab.kind === 'file' ? tab.path : tab.relPath;
    const base = pathBaseName(raw);
    if (duplicate) {
      const parent = tab.kind === 'diff' ? tab.repoLabel : pathParentDir(raw);
      const leaf = parent === null ? null : pathBaseName(parent);
      labels.set(tab.id, leaf === null ? base : `${base} · ${leaf}`);
    } else {
      labels.set(tab.id, base);
    }
  }
  return labels;
}
