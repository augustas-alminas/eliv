/* oxlint-disable prefer-readonly-parameter-types -- reactive rune store managing profile version probes & updates */
import type { ApiClient } from './api';
import { applyProfileVersionUpdates, findRunningUpdateForProfile, upsertProfileUpdate } from './profile-update-helpers';
import type { ProfilePublic, ProfileUpdateView, ServerEvent } from './types';

/** Safety expiry slightly past the server's 4s probe timeout so missed WS events never lock Refresh. */
const PROBING_SAFETY_MS = 6000;

export interface ProfileListHost {
  profiles: readonly ProfilePublic[];
}

export interface ProfileUpdatesApiHost {
  readonly profileUpdates: Pick<ApiClient['profileUpdates'], 'refreshVersions' | 'start' | 'cancel' | 'dismiss'>;
}

export class ProfileUpdatesStore {
  readonly #api: ProfileUpdatesApiHost;
  readonly #refreshTrackers = new Set<Set<string>>();
  readonly #probeTimers = new Map<string, ReturnType<typeof setTimeout>>();
  #onBackgroundFinish: ((run: ProfileUpdateView) => void) | null = null;

  runs = $state.raw<readonly ProfileUpdateView[]>([]);
  activeRunId = $state<string | null>(null);
  probingNames = $state<ReadonlySet<string>>(new Set());
  startingProfile = $state<string | null>(null);
  cancellingId = $state<string | null>(null);

  constructor(api: ProfileUpdatesApiHost) {
    this.#api = api;
  }

  readonly activeRun = $derived(
    this.activeRunId === null ? undefined : this.runs.find((r) => r.run_id === this.activeRunId),
  );

  setBackgroundFinishHandler(handler: ((run: ProfileUpdateView) => void) | null): void {
    this.#onBackgroundFinish = handler;
  }

  reset(list: readonly ProfileUpdateView[]): void {
    this.runs = list.toSorted((a, b) => b.started_at - a.started_at);
    if (this.activeRunId !== null && !this.runs.some((r) => r.run_id === this.activeRunId)) {
      this.activeRunId = null;
    }
    this.#clearAllProbing();
  }

  applyEvent(host: ProfileListHost, event: ServerEvent): boolean {
    if (event.type === 'profile.removed') {
      this.#clearProbingNames([event.name]);
      return false;
    }
    if (event.type === 'profile.versions_updated') {
      host.profiles = applyProfileVersionUpdates(host.profiles, event.updates);
      const names = event.updates.map((u) => u.name);
      for (const tracker of this.#refreshTrackers) {
        for (const name of names) tracker.add(name);
      }
      this.#clearProbingNames(names);
      return true;
    }
    if (event.type === 'profile.update_changed') {
      const prev = this.runs.find((r) => r.run_id === event.update.run_id);
      this.runs = upsertProfileUpdate(this.runs, event.update);
      const next = this.runs.find((r) => r.run_id === event.update.run_id);
      if (
        prev?.state === 'running' &&
        next !== undefined &&
        next.state !== 'running' &&
        this.activeRunId !== next.run_id
      ) {
        this.#onBackgroundFinish?.(next);
      }
      return true;
    }
    return false;
  }

  isProbing(name: string): boolean {
    return this.probingNames.has(name);
  }

  runningForProfile(profile: ProfilePublic): ProfileUpdateView | undefined {
    return findRunningUpdateForProfile(this.runs, profile);
  }

  async refreshVersions(host: ProfileListHost, force = false): Promise<void> {
    const wsSeen = new Set<string>();
    this.#refreshTrackers.add(wsSeen);
    try {
      const resp = await this.#api.profileUpdates.refreshVersions(force);
      // Skip profiles already updated over WebSocket while this request was in flight so stale HTTP
      // nulls cannot overwrite fresh versions or re-add completed probes.
      const updates = Object.entries(resp.versions)
        .filter(([name]) => !wsSeen.has(name))
        .map(([name, ver]) => (ver === null ? { name } : { name, version: ver }));
      host.profiles = applyProfileVersionUpdates(host.profiles, updates);
      const stillProbing = resp.probing.filter((name) => !wsSeen.has(name));
      this.#setProbingNames(stillProbing);
    } finally {
      this.#refreshTrackers.delete(wsSeen);
    }
  }

  async start(profileName: string): Promise<ProfileUpdateView> {
    this.startingProfile = profileName;
    try {
      const run = await this.#api.profileUpdates.start(profileName);
      this.runs = upsertProfileUpdate(this.runs, run);
      this.activeRunId = run.run_id;
      return run;
    } finally {
      if (this.startingProfile === profileName) this.startingProfile = null;
    }
  }

  openRun(runId: string): void {
    if (this.runs.some((r) => r.run_id === runId)) this.activeRunId = runId;
  }

  async cancel(runId: string): Promise<void> {
    this.cancellingId = runId;
    try {
      const updated = await this.#api.profileUpdates.cancel(runId);
      this.runs = upsertProfileUpdate(this.runs, updated);
    } finally {
      if (this.cancellingId === runId) this.cancellingId = null;
    }
  }

  async closeOrDismiss(runId: string): Promise<void> {
    const run = this.runs.find((r) => r.run_id === runId);
    if (this.activeRunId === runId) this.activeRunId = null;
    if (run === undefined || run.state === 'running') return;
    await this.dismissFinished(runId);
  }

  async dismissFinished(runId: string): Promise<void> {
    const run = this.runs.find((r) => r.run_id === runId);
    if (run === undefined || run.state === 'running') return;
    this.runs = this.runs.filter((r) => r.run_id !== runId);
    try {
      await this.#api.profileUpdates.dismiss(runId);
    } catch {
      // Server may have already pruned or dismissed the run.
    }
  }

  #setProbingNames(names: readonly string[]): void {
    this.#clearAllProbing();
    if (names.length === 0) return;
    this.probingNames = new Set(names);
    for (const name of this.probingNames) {
      this.#probeTimers.set(
        name,
        setTimeout(() => {
          this.#clearProbingNames([name]);
        }, PROBING_SAFETY_MS),
      );
    }
  }

  #clearProbingNames(names: readonly string[]): void {
    let changed = false;
    const next = new Set(this.probingNames);
    for (const name of names) {
      const timer = this.#probeTimers.get(name);
      if (timer !== undefined) {
        clearTimeout(timer);
        this.#probeTimers.delete(name);
      }
      if (next.delete(name)) changed = true;
    }
    if (changed) this.probingNames = next;
  }

  #clearAllProbing(): void {
    for (const timer of this.#probeTimers.values()) clearTimeout(timer);
    this.#probeTimers.clear();
    if (this.probingNames.size > 0) this.probingNames = new Set();
  }
}
