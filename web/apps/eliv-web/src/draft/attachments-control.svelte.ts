/* oxlint-disable prefer-readonly-parameter-types -- drives the live WorkbenchStore, DOM events and uploads */
import { SvelteMap } from 'svelte/reactivity';
import {
  attachmentProblem,
  baseName,
  isImageAttachment,
  loadOf,
  isUploadAborted,
  pastedFileName,
  type AttachHold,
  type DraftAttachment,
  type DraftRecord,
  type WorkbenchStore,
} from '$core';

/** A file on its way to the daemon: uploaded from this window, or copied from a dropped desktop path. */
export interface PendingUpload {
  readonly key: string;
  readonly draftId: string;
  readonly name: string;
  readonly size: number;
  /** Local object URL while an image uploads, so its tile keeps the same shape from start to finish. */
  readonly preview: string | null;
  /** Share sent so far, 0 to 1; `null` while a desktop copy runs, which reports none. */
  readonly progress: number | null;
  readonly abort: (() => void) | null;
}

export interface AttachNotice {
  readonly tone: 'fail' | 'warn';
  readonly text: string;
}

interface Candidate {
  readonly file: File;
  readonly name: string;
  readonly size: number;
}

let lastKey = 0;
function nextKey(): string {
  lastKey += 1;
  return `upload-${String(lastKey)}`;
}

function messageOf(err: unknown): string {
  return err instanceof Error ? err.message : 'Something went wrong';
}

function draggedFiles(event: DragEvent): boolean {
  return event.dataTransfer?.types.includes('Files') === true;
}

/** The composer's attachments: the ones the draft holds, the ones on their way, and the ways files come in. */
export class AttachmentsControl {
  readonly #store: WorkbenchStore;
  /** Thumbnails of images attached from this window, by attachment ID; any other file shows an icon. */
  readonly #previews = new SvelteMap<string, string>();
  uploads = $state.raw<readonly PendingUpload[]>([]);
  notices = $state.raw<readonly AttachNotice[]>([]);
  /** How many files are dragged over the composer box right now; 0 when none. */
  dragCount = $state(0);
  fileInput = $state<HTMLInputElement | undefined>();

  constructor(store: WorkbenchStore) {
    this.#store = store;
  }

  readonly saved = $derived.by((): readonly DraftAttachment[] => this.#store.drafts.activeAttachments);
  readonly pending = $derived.by((): readonly PendingUpload[] =>
    this.uploads.filter((upload) => upload.draftId === this.#store.drafts.activeId),
  );
  /** Files are still on their way: the session cannot start yet. */
  readonly busy = $derived(this.pending.length > 0);
  readonly hasFiles = $derived(this.saved.length > 0 || this.pending.length > 0);
  readonly takesFiles = $derived.by((): boolean => {
    const profile = this.#store.profiles.find((p) => p.name === this.#store.drafts.working.profile);
    return profile?.harness !== 'shell';
  });

  preview(attachment: DraftAttachment): string | null {
    return this.#previews.get(attachment.id) ?? null;
  }

  pick = (): void => {
    this.fileInput?.click();
  };

  onPicked = (event: Event): void => {
    const input = event.currentTarget;
    if (!(input instanceof HTMLInputElement)) return;
    const files = Array.from(input.files ?? []);
    input.value = '';
    void this.addFiles(files);
  };

  /** A pasted file is attached; pasted text is left to the prompt. */
  onPaste = (event: ClipboardEvent): void => {
    const files = Array.from(event.clipboardData?.files ?? []);
    if (files.length === 0) return;
    event.preventDefault();
    const now = new Date();
    void this.addFiles(files, (file) => pastedFileName(file, now));
  };

  onDragOver = (event: DragEvent): void => {
    if (!draggedFiles(event)) return;
    event.preventDefault();
    if (event.dataTransfer !== null) event.dataTransfer.dropEffect = this.takesFiles ? 'copy' : 'none';
    this.dragCount = this.takesFiles ? Math.max(1, event.dataTransfer?.items.length ?? 1) : 0;
  };

  onDragLeave = (event: DragEvent): void => {
    const box = event.currentTarget;
    const next = event.relatedTarget;
    if (box instanceof Node && next instanceof Node && box.contains(next)) return;
    this.dragCount = 0;
  };

  /** A browser drop: files are uploaded; a folder is named and left out. */
  onDrop = (event: DragEvent): void => {
    if (!draggedFiles(event)) return;
    event.preventDefault();
    this.dragCount = 0;
    this.notices = [];
    if (!this.takesFiles) {
      this.#notify('warn', 'Shell takes no attachments. Pick another profile to attach files.');
      return;
    }
    const files: File[] = [];
    for (const item of Array.from(event.dataTransfer?.items ?? [])) {
      const entry = typeof item.webkitGetAsEntry === 'function' ? item.webkitGetAsEntry() : null;
      const file = item.getAsFile();
      if (entry?.isDirectory === true) this.#notify('warn', `${entry.name}: Folders cannot be attached yet`);
      else if (file !== null) files.push(file);
    }
    void this.addFiles(files, (file) => file.name, false);
  };

  /** A desktop drop hands over paths: the daemon copies the files. */
  onDesktopDrop = (paths: readonly string[]): void => {
    void this.addPaths(paths);
  };

  onDesktopHover = (fileCount: number): void => {
    this.dragCount = fileCount;
  };

  async addFiles(files: readonly File[], nameOf = (file: File) => file.name, fresh = true): Promise<void> {
    if (files.length === 0) return;
    if (fresh) this.notices = [];
    const accepted = this.#screen(files.map((file) => ({ file, name: nameOf(file), size: file.size })));
    const hold = accepted.length === 0 ? null : await this.#hold();
    if (hold === null) return;
    try {
      await Promise.allSettled(accepted.map((candidate) => this.#upload(hold.draftId, candidate)));
    } finally {
      hold.release();
    }
  }

  async addPaths(paths: readonly string[]): Promise<void> {
    if (paths.length === 0) return;
    this.notices = [];
    const hold = await this.#hold();
    if (hold === null) return;
    const keys = new Set(paths.map((path) => this.#begin({ draftId: hold.draftId, name: baseName(path), size: 0 })));
    try {
      const result = await this.#store.api.attachments.attachPaths(hold.draftId, paths);
      if (!this.#hasDraft(hold.draftId)) return;
      for (const attachment of result.added) this.#store.drafts.noteAttachment(hold.draftId, attachment);
      for (const refused of result.refused) {
        const tone = refused.reason.startsWith('Folders') ? 'warn' : 'fail';
        this.#notifyFor(hold.draftId, tone, `${baseName(refused.path)}: ${refused.reason}`);
      }
    } catch (err) {
      this.#notifyFor(hold.draftId, 'fail', messageOf(err));
    } finally {
      this.uploads = this.uploads.filter((upload) => !keys.has(upload.key));
      hold.release();
    }
  }

  remove = async (attachment: DraftAttachment): Promise<void> => {
    const draftId = this.#store.drafts.activeId;
    if (draftId === null) return;
    try {
      await this.#store.api.attachments.remove(draftId, attachment.id);
      this.#store.drafts.dropAttachment(draftId, attachment.id);
      this.#forgetPreview(attachment.id);
    } catch (err) {
      this.#notifyFor(draftId, 'fail', `${attachment.name}: ${messageOf(err)}`);
    }
  };

  cancel = (upload: PendingUpload): void => {
    upload.abort?.();
  };

  /** Aborts uploads for drafts that were discarded or sent, and releases image previews no draft still holds. */
  pruneGoneDrafts(list: readonly DraftRecord[]): void {
    const draftIds = new Set(list.map((draft) => draft.id));
    for (const upload of this.uploads) {
      if (!draftIds.has(upload.draftId)) upload.abort?.();
    }
    if (this.#previews.size === 0) return;
    const attachmentIds = new Set<string>();
    for (const draft of list) {
      for (const attachment of draft.attachments) attachmentIds.add(attachment.id);
    }
    for (const id of Array.from(this.#previews.keys())) {
      if (!attachmentIds.has(id)) this.#forgetPreview(id);
    }
  }

  /** Another draft is in the composer: what was said about the last one no longer applies. */
  reset(): void {
    this.notices = [];
    this.dragCount = 0;
  }

  dispose(): void {
    for (const url of this.#previews.values()) URL.revokeObjectURL(url);
    this.#previews.clear();
  }

  /** The files a draft can still take, in order; each one refused is named. */
  #screen(candidates: readonly Candidate[]): readonly Candidate[] {
    if (!this.takesFiles) {
      this.#notify('warn', 'Shell takes no attachments. Pick another profile to attach files.');
      return [];
    }
    let load = loadOf([...this.saved, ...this.pending]);
    const accepted: Candidate[] = [];
    for (const candidate of candidates) {
      const problem = attachmentProblem(load, candidate);
      if (problem !== null) {
        this.#notify('fail', problem);
        continue;
      }
      accepted.push(candidate);
      load = { count: load.count + 1, bytes: load.bytes + candidate.size };
    }
    return accepted;
  }

  async #hold(): Promise<AttachHold | null> {
    if (!this.takesFiles) {
      this.#notify('warn', 'Shell takes no attachments. Pick another profile to attach files.');
      return null;
    }
    const hold = await this.#store.drafts.holdForAttachments();
    if (hold === null) this.#notify('warn', 'Choose a project and a profile before attaching files.');
    return hold;
  }

  async #upload(draftId: string, candidate: Candidate): Promise<void> {
    const { file, name } = candidate;
    const preview = isImageAttachment({ name, mime: file.type }) ? URL.createObjectURL(file) : null;
    const key = this.#begin({ draftId, name, size: file.size, preview, progress: 0 });
    const handle = this.#store.api.attachments.upload(draftId, file, name, (share) => {
      this.#patch(key, { progress: share });
    });
    this.#patch(key, { abort: handle.abort });
    try {
      const attachment = await handle.done;
      if (!this.#hasDraft(draftId)) {
        if (preview !== null) URL.revokeObjectURL(preview);
        return;
      }
      if (preview !== null) this.#previews.set(attachment.id, preview);
      this.#store.drafts.noteAttachment(draftId, attachment);
    } catch (err) {
      if (preview !== null) URL.revokeObjectURL(preview);
      if (!isUploadAborted(err)) this.#notifyFor(draftId, 'fail', `${name}: ${messageOf(err)}`);
    } finally {
      this.uploads = this.uploads.filter((upload) => upload.key !== key);
    }
  }

  #hasDraft(draftId: string): boolean {
    return this.#store.drafts.list.some((draft) => draft.id === draftId);
  }

  #notifyFor(draftId: string, tone: AttachNotice['tone'], text: string): void {
    if (this.#store.drafts.activeId === draftId) this.#notify(tone, text);
  }

  /** Shows a file on its way; a desktop copy reports no progress. */
  #begin(
    entry: Pick<PendingUpload, 'draftId' | 'name' | 'size'> & {
      readonly preview?: string | null;
      readonly progress?: number;
    },
  ): string {
    const key = nextKey();
    this.uploads = [...this.uploads, { key, preview: null, progress: null, abort: null, ...entry }];
    return key;
  }

  #patch(key: string, change: Partial<Pick<PendingUpload, 'progress' | 'abort'>>): void {
    this.uploads = this.uploads.map((upload) => (upload.key === key ? { ...upload, ...change } : upload));
  }

  #notify(tone: AttachNotice['tone'], text: string): void {
    this.notices = [...this.notices, { tone, text }];
  }

  #forgetPreview(id: string): void {
    const url = this.#previews.get(id);
    if (url === undefined) return;
    URL.revokeObjectURL(url);
    this.#previews.delete(id);
  }
}
