/* oxlint-disable prefer-readonly-parameter-types -- reactive rune store managing profile version probes & updates */
import type { ApiClient } from './api';
import { applyProfileVersionUpdates, findRunningUpdateForProfile, upsertProfileUpdate } from './profile-update-helpers';
import type { ProfilePublic, ProfileUpdateView, ServerEvent } from './types';

export interface ProfileListHost {
  profiles: readonly ProfilePublic[];
}

export class ProfileUpdatesStore {
  readonly #api: ApiClient;

  runs = $state.raw<readonly ProfileUpdateView[]>([]);
  activeRunId = $state<string | null>(null);
  probingNames = $state<ReadonlySet<string>>(new Set());
  startingProfile = $state<string | null>(null);
  cancellingId = $state<string | null>(null);

  constructor(api: ApiClient) {
    this.#api = api;
  }

  readonly activeRun = $derived(
    this.activeRunId === null ? undefined : this.runs.find((r) => r.run_id === this.activeRunId),
  );

  reset(list: readonly ProfileUpdateView[]): void {
    this.runs = list.toSorted((a, b) => b.started_at - a.started_at);
    if (this.activeRunId !== null && !this.runs.some((r) => r.run_id === this.activeRunId)) {
      this.activeRunId = null;
    }
  }

  applyEvent(host: ProfileListHost, event: ServerEvent): boolean {
    if (event.type === 'profile.versions_updated') {
      host.profiles = applyProfileVersionUpdates(host.profiles, event.updates);
      if (this.probingNames.size > 0) {
        const next = new Set(this.probingNames);
        for (const u of event.updates) next.delete(u.name);
        this.probingNames = next;
      }
      return true;
    }
    if (event.type === 'profile.update_changed') {
      this.runs = upsertProfileUpdate(this.runs, event.update);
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
    const resp = await this.#api.profileUpdates.refreshVersions(force);
    const updates = Object.entries(resp.versions).map(([name, ver]) =>
      ver === null ? { name } : { name, version: ver },
    );
    host.profiles = applyProfileVersionUpdates(host.profiles, updates);
    this.probingNames = new Set(resp.probing);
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
    this.runs = this.runs.filter((r) => r.run_id !== runId);
    try {
      await this.#api.profileUpdates.dismiss(runId);
    } catch {
      // Server may have already pruned or dismissed the run.
    }
  }
}
