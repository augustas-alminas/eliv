/* oxlint-disable prefer-readonly-parameter-types -- live rune store for per-session repos & git changes */
import type { ApiClient } from './api';
import { normalizePathKey } from './store-helpers';
import type { DiffMode, SessionChangesResponse, SessionRepoEntry } from './types';

export class SessionActivityStore {
  readonly #api: ApiClient;
  repos = $state.raw<readonly SessionRepoEntry[]>([]);
  changes = $state.raw<SessionChangesResponse | null>(null);
  /** `null` until the first load picks the layout's default (`getSessionChanges`); reset per session. */
  mode = $state<DiffMode | null>(null);
  loadingChanges = $state(false);
  changesError = $state<string | null>(null);
  #sessionId: string | null = null;
  #reposEpoch = 0;
  #changesEpoch = 0;

  constructor(api: ApiClient) {
    this.#api = api;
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

  bindSession(sessionId: string | null): void {
    if (this.#sessionId === sessionId) return;
    this.#sessionId = sessionId;
    this.#reposEpoch += 1;
    this.#changesEpoch += 1;
    this.repos = [];
    this.changes = null;
    this.mode = null;
    this.changesError = null;
    this.loadingChanges = false;
    if (sessionId !== null) void this.loadRepos(sessionId);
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
