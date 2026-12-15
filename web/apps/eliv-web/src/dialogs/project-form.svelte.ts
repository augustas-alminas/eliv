/* oxlint-disable prefer-readonly-parameter-types -- folder browser controller mutating Svelte 5 rune state */
import { folderKey, type FolderRequest, type FsEntry, type FsRootShortcut, type WorkbenchStore } from '$core';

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

  included(request: FolderRequest | null, path: string): boolean {
    return request?.paths.some((p) => folderKey(p) === folderKey(path)) ?? false;
  }

  #sequence = 0;

  async load(store: WorkbenchStore, path?: string): Promise<void> {
    const seq = ++this.#sequence;
    const request = store.folderRequest;
    this.loading = true;
    this.error = undefined;
    try {
      const res = await store.api.browseFs(path);
      if (seq !== this.#sequence || request !== store.folderRequest) return;
      this.currentPath = res.current;
      this.parentPath = res.parent;
      this.roots = res.roots;
      this.entries =
        request === null
          ? res.entries
          : res.entries.map((entry) => ({
              name: entry.name,
              path: entry.path,
              is_git: entry.is_git,
              already_added: this.included(request, entry.path),
            }));
      this.filter = '';
    } catch (err) {
      if (seq !== this.#sequence) return;
      this.currentPath = '';
      this.entries = [];
      this.error = err instanceof Error ? err.message : 'Could not read directory.';
    } finally {
      if (seq === this.#sequence) this.loading = false;
    }
  }

  async pickNative(store: WorkbenchStore): Promise<void> {
    const request = store.folderRequest;
    this.picking = true;
    this.error = undefined;
    try {
      const res = await store.api.pickFolder();
      if (res.path !== null && store.addProjectOpen && request === store.folderRequest) {
        await this.registerPath(store, res.path, res.name ?? undefined);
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
      const request = store.folderRequest;
      if (request !== null) {
        if (this.included(request, path)) {
          this.error = 'This folder is already part of the project.';
          return;
        }
        if ((await request.onselect(path)) && store.folderRequest === request) store.addProjectOpen = false;
        return;
      }
      await store.addProject(name === undefined ? { path } : { path, name });
    } catch (err) {
      this.error = err instanceof Error ? err.message : 'Failed to add project.';
    } finally {
      this.addingPath = null;
    }
  }
}
