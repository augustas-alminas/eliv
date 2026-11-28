/* oxlint-disable prefer-readonly-parameter-types -- dialog controller mutating live Svelte 5 rune state */
import type { Segment, Toaster } from 'veil-ui';
import type { ImportableSession, ProfilePublic, WorkbenchStore } from '$core';

export function importProfileSegments(profiles: readonly ProfilePublic[]): readonly Segment[] {
  const importable = profiles.filter((p) => p.supports_import);
  return [
    { value: 'all', label: 'All' },
    ...importable.map((profile) => ({
      value: profile.name,
      label: profile.label,
    })),
  ];
}

export function importItemKey(item: ImportableSession): string {
  return `${item.profile_name}:${item.native_session_id}`;
}

export class ImportSessionControl {
  selectedProfile = $state('all');
  includeOtherDirs = $state(false);
  bulkAsSettled = $state(true);
  query = $state('');
  sessions = $state.raw<readonly ImportableSession[]>([]);
  totalAvailable = $state(0);
  selectedKeys = $state<ReadonlySet<string>>(new Set());
  loading = $state(false);
  bulkImporting = $state(false);
  importingKey = $state<string | null>(null);
  error = $state<string | undefined>();
  #loadSeq = 0;

  readonly filtered = $derived.by((): readonly ImportableSession[] => {
    const q = this.query.trim().toLowerCase();
    if (q === '') return this.sessions;
    return this.sessions.filter(
      (item) =>
        item.title.toLowerCase().includes(q) ||
        (item.preview?.toLowerCase().includes(q) ?? false) ||
        (item.cwd?.toLowerCase().includes(q) ?? false) ||
        (item.git_branch?.toLowerCase().includes(q) ?? false) ||
        item.profile_name.toLowerCase().includes(q) ||
        item.native_session_id.toLowerCase().includes(q),
    );
  });

  readonly unimportedFiltered = $derived(this.filtered.filter((item) => item.already_imported_session_id === null));

  readonly selectedItems = $derived(
    this.unimportedFiltered.filter((item) => this.selectedKeys.has(importItemKey(item))),
  );

  readonly bulkTargets = $derived(this.selectedItems.length > 0 ? this.selectedItems : this.unimportedFiltered);

  readonly allSelected = $derived(
    this.unimportedFiltered.length > 0 && this.selectedItems.length === this.unimportedFiltered.length,
  );

  readonly someSelected = $derived(
    this.selectedItems.length > 0 && this.selectedItems.length < this.unimportedFiltered.length,
  );

  reset(): void {
    this.selectedProfile = 'all';
    this.includeOtherDirs = false;
    this.bulkAsSettled = true;
    this.query = '';
    this.selectedKeys = new Set();
    this.totalAvailable = 0;
    this.error = undefined;
  }

  toggleSelect(key: string): void {
    const next = new Set(this.selectedKeys);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    this.selectedKeys = next;
  }

  toggleSelectAll(): void {
    if (this.allSelected) {
      this.selectedKeys = new Set();
      return;
    }
    this.selectedKeys = new Set(this.unimportedFiltered.map(importItemKey));
  }

  async load(store: WorkbenchStore, projectId: string, limitOverride?: number): Promise<void> {
    const seq = ++this.#loadSeq;
    this.loading = true;
    this.error = undefined;
    const limit = limitOverride ?? (this.includeOtherDirs ? 100 : 500);
    try {
      const res = await store.api.listImportableSessions(projectId, {
        profile: this.selectedProfile,
        allDirs: this.includeOtherDirs,
        limit,
      });
      if (seq !== this.#loadSeq) return;
      this.sessions = res.sessions;
      this.totalAvailable = res.total_available;
      this.selectedKeys = new Set();
    } catch (err) {
      if (seq !== this.#loadSeq) return;
      this.error = err instanceof Error ? err.message : 'Failed to discover native sessions.';
      this.sessions = [];
      this.totalAvailable = 0;
    } finally {
      if (seq === this.#loadSeq) this.loading = false;
    }
  }

  async loadAll(store: WorkbenchStore, projectId: string): Promise<void> {
    await this.load(store, projectId, Math.min(2000, Math.max(this.totalAvailable, 500)));
  }

  async importItem(
    store: WorkbenchStore,
    projectId: string,
    item: ImportableSession,
    resume: boolean,
    toaster: Toaster,
  ): Promise<void> {
    const key = importItemKey(item);
    this.importingKey = key;
    this.error = undefined;
    try {
      const session = await store.importSession({
        project_id: projectId,
        profile: item.profile_name,
        native_session_id: item.native_session_id,
        title: item.title,
        cwd: item.cwd,
        git_branch: item.git_branch,
        transcript_path: item.transcript_path,
        created_at: item.created_at,
        last_activity_at: item.updated_at,
        settled: false,
        resume,
      });
      store.closeImportSessions();
      toaster.show(resume ? `Resumed "${session.title}"` : `Imported "${session.title}"`);
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Failed to import session.';
      this.error = msg;
      toaster.show(msg);
    } finally {
      this.importingKey = null;
    }
  }

  async importBulk(store: WorkbenchStore, projectId: string, toaster: Toaster): Promise<void> {
    const targets = this.bulkTargets;
    if (targets.length === 0) return;
    this.bulkImporting = true;
    this.error = undefined;
    try {
      const res = await store.importSessionsBatch({
        project_id: projectId,
        settled: this.bulkAsSettled,
        items: targets.map((item) => ({
          profile: item.profile_name,
          native_session_id: item.native_session_id,
          title: item.title,
          cwd: item.cwd,
          git_branch: item.git_branch,
          transcript_path: item.transcript_path,
          created_at: item.created_at,
          last_activity_at: item.updated_at,
        })),
      });
      this.selectedKeys = new Set();
      const suffix = this.bulkAsSettled ? ' (settled)' : '';
      toaster.show(
        `Imported ${String(res.created_count)} ${res.created_count === 1 ? 'session' : 'sessions'}${suffix}`,
      );
      await this.load(store, projectId, Math.max(this.sessions.length, this.includeOtherDirs ? 100 : 500));
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Bulk import failed.';
      this.error = msg;
      toaster.show(msg);
    } finally {
      this.bulkImporting = false;
    }
  }

  async openExisting(store: WorkbenchStore, item: ImportableSession, toaster: Toaster): Promise<void> {
    const existingId = item.already_imported_session_id;
    if (existingId === null) return;
    if (item.already_imported_settled) {
      const key = importItemKey(item);
      this.importingKey = key;
      try {
        await store.settleSession(existingId, false);
        toaster.show('Session reopened');
      } catch (err) {
        toaster.show(err instanceof Error ? err.message : 'Failed to reopen session.');
        return;
      } finally {
        this.importingKey = null;
      }
    }
    store.closeImportSessions();
    store.selectSession(existingId);
  }
}
