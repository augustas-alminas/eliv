/* oxlint-disable prefer-readonly-parameter-types -- live rune store for per-session repos & git changes */
import type { ApiClient } from './api';
import { normalizePathKey } from './store-helpers';
import type { DiffMode, SessionChangesResponse, SessionRepoEntry } from './types';

export type SessionActivityApi = Pick<ApiClient, 'listSessionRepos' | 'getSessionChanges' | 'addSessionRepo'>;

export class SessionActivityStore {
  readonly #api: SessionActivityApi;
  repos = $state.raw<readonly SessionRepoEntry[]>([]);
  changes = $state.raw<SessionChangesResponse | null>(null);
  /** `null` until seeded from saved session UI state or resolved by the first `getSessionChanges` response. */
  mode = $state<DiffMode | null>(null);
  loadingChanges = $state(false);
  changesError = $state<string | null>(null);
  #sessionId: string | null = null;
  #reposEpoch = 0;
  #changesEpoch = 0;
  #persistMode: ((sessionId: string, mode: DiffMode) => Promise<void>) | null = null;

  constructor(api: SessionActivityApi) {
    this.#api = api;
  }

  bindPersist(persistMode: (sessionId: string, mode: DiffMode) => Promise<void>): void {
    this.#persistMode = persistMode;
  }

  /** Fast path -> git status code map (`M`, `A`, `D`, `?`, `R`) used to annotate the docked File Tree. */
  readonly statusByPath = $derived.by((): ReadonlyMap<string, string> => {
    const map = new Map<string, string>();
    const report = this.changes;
    if (report === null) return map;
    for (const repo of report.repos) {
      for (const file of repo.files) {
        map.set(normalizePathKey(file.path), file.status);
      }
    }
    return map;
  });

  bindSession(sessionId: string | null, savedMode?: DiffMode): void {
    if (this.#sessionId === sessionId) return;
    this.#sessionId = sessionId;
    this.#reposEpoch += 1;
    this.#changesEpoch += 1;
    this.repos = [];
    this.changes = null;
    this.mode = savedMode ?? null;
    this.changesError = null;
    this.loadingChanges = false;
    if (sessionId !== null) void this.loadRepos(sessionId);
  }

  /** Syncs a persisted mode from bootstrap or another client's `session.ui_state_updated` event. */
  syncMode(sessionId: string, savedMode: DiffMode | undefined): void {
    if (this.#sessionId !== sessionId || savedMode === undefined || this.mode === savedMode) return;
    this.mode = savedMode;
    if (this.changes !== null || this.loadingChanges) {
      void this.loadChanges(sessionId, savedMode);
    }
  }

  async setMode(sessionId: string, mode: DiffMode): Promise<void> {
    if (this.#sessionId !== sessionId) return;
    if (this.mode === mode && this.changes !== null) return;
    this.mode = mode;
    const epoch = ++this.#changesEpoch;
    if (this.#persistMode !== null) {
      try {
        await this.#persistMode(sessionId, mode);
      } catch {
        // Fall through so loadChanges still updates or surfaces connectivity errors cleanly.
      }
    }
    if (epoch !== this.#changesEpoch || this.#sessionId !== sessionId || this.mode !== mode) return;
    await this.loadChanges(sessionId, mode);
  }

  async loadRepos(sessionId: string): Promise<void> {
    const epoch = ++this.#reposEpoch;
    try {
      const list = await this.#api.listSessionRepos(sessionId);
      if (epoch !== this.#reposEpoch || this.#sessionId !== sessionId) return;
      this.repos = list;
    } catch {
      if (epoch === this.#reposEpoch && this.#sessionId === sessionId) this.repos = [];
    }
  }

  async loadChanges(sessionId: string, nextMode?: DiffMode): Promise<void> {
    if (this.#sessionId !== sessionId) return;
    if (nextMode !== undefined) this.mode = nextMode;
    const mode = this.mode ?? undefined;
    const epoch = ++this.#changesEpoch;
    this.loadingChanges = true;
    this.changesError = null;
    try {
      const result = await this.#api.getSessionChanges(sessionId, mode);
      if (epoch !== this.#changesEpoch || this.#sessionId !== sessionId) return;
      this.changes = result;
      this.mode = result.mode;
      // Keep the lightweight repos shortcut list synced with any repos discovered during probe.
      const discovered = result.repos
        .filter((r): r is typeof r & { readonly repo_root: string } => r.repo_root !== null)
        .map((r) => ({ repo_root: r.repo_root, label: r.label }));
      if (discovered.length > 0) this.repos = mergeRepoEntries(this.repos, discovered);
    } catch (err) {
      if (epoch !== this.#changesEpoch || this.#sessionId !== sessionId) return;
      this.changesError = err instanceof Error ? err.message : 'Failed to inspect git changes';
    } finally {
      if (epoch === this.#changesEpoch) this.loadingChanges = false;
    }
  }

  async addRepo(sessionId: string, path: string): Promise<SessionRepoEntry> {
    const entry = await this.#api.addSessionRepo(sessionId, path);
    if (this.#sessionId === sessionId) {
      this.repos = mergeRepoEntries([entry], this.repos);
      void this.loadChanges(sessionId);
    }
    return entry;
  }
}

function mergeRepoEntries(
  primary: readonly SessionRepoEntry[],
  secondary: readonly SessionRepoEntry[],
): readonly SessionRepoEntry[] {
  const seen = new Set<string>();
  const out: SessionRepoEntry[] = [];
  for (const item of [...primary, ...secondary]) {
    const key = normalizePathKey(item.repo_root);
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(item);
  }
  return out;
}
