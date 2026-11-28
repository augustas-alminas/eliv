/* oxlint-disable prefer-readonly-parameter-types -- folder browser controller mutating Svelte 5 rune state */
import type { FsEntry, FsRootShortcut, WorkbenchStore } from '$core';

export class AddProjectForm {
  currentPath = $state('');
  parentPath = $state<string | null>(null);
  roots = $state.raw<readonly FsRootShortcut[]>([]);
  entries = $state.raw<readonly FsEntry[]>([]);
  filter = $state('');
  loading = $state(false);
  picking = $state(false);
  addingPath = $state<string | null>(null);
  error = $state<string | undefined>();

  readonly filteredEntries = $derived.by((): readonly FsEntry[] => {
    const q = this.filter.trim().toLowerCase();
    if (q === '') return this.entries;
    return this.entries.filter((entry) => entry.name.toLowerCase().includes(q));
  });

  async load(store: WorkbenchStore, path?: string): Promise<void> {
    this.loading = true;
    this.error = undefined;
    try {
      const res = await store.api.browseFs(path);
      this.currentPath = res.current;
      this.parentPath = res.parent;
      this.roots = res.roots;
      this.entries = res.entries;
      this.filter = '';
    } catch (err) {
      this.error = err instanceof Error ? err.message : 'Could not read directory.';
    } finally {
      this.loading = false;
    }
  }

  async pickNative(store: WorkbenchStore): Promise<void> {
    this.picking = true;
    this.error = undefined;
    try {
      const res = await store.api.pickFolder();
      if (res.path !== null) {
        await store.addProject(res.name === null ? { path: res.path } : { path: res.path, name: res.name });
      }
    } catch (err) {
      this.error = err instanceof Error ? err.message : 'Folder picker failed.';
    } finally {
      this.picking = false;
    }
  }

  async registerPath(store: WorkbenchStore, path: string, name?: string): Promise<void> {
    this.addingPath = path;
    this.error = undefined;
    try {
      await store.addProject(name === undefined ? { path } : { path, name });
    } catch (err) {
      this.error = err instanceof Error ? err.message : 'Failed to add project.';
    } finally {
      this.addingPath = null;
    }
  }
}
