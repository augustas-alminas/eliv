/* oxlint-disable prefer-readonly-parameter-types -- fakes stand in for the live API client and workbench */
import { describe, expect, it } from 'vitest';
import {
  ApiClient,
  ATTACHMENT_MAX_BYTES,
  attachmentExtension,
  attachDesktopFileDrop,
  attachDropLabel,
  attachmentProblem,
  attachmentsLabel,
  attachmentUsage,
  baseName,
  canRestoreDiscardedDraft,
  DESKTOP_FILE_DROP_EVENT,
  discardDraftMessage,
  DRAFT_ATTACHMENTS_MAX_BYTES,
  DRAFT_ATTACHMENTS_MAX_COUNT,
  draftLabel,
  DraftsStore,
  formatBytes,
  isImageAttachment,
  pastedFileName,
  upsertDraft,
  withAttachment,
  withoutAttachment,
  type DraftAttachment,
  type DraftHost,
  type DraftInput,
  type DraftRecord,
  type DropTargetSurface,
  type ProfilePublic,
  type ProjectRecord,
} from '$core';

function attachment(id: string, name: string, size = 10): DraftAttachment {
  return { id, name, size, mime: null, created_at: 1 };
}

function record(id: string, body: string, attachments: readonly DraftAttachment[] = []): DraftRecord {
  return {
    id,
    project_id: 'app',
    profile_name: 'claude',
    model: null,
    effort: null,
    cwd: null,
    body,
    editor_state: null,
    created_at: 1,
    updated_at: 1,
    attachments,
  };
}

describe('attachment helpers', () => {
  it('formats sizes in binary units', () => {
    expect(formatBytes(18)).toBe('18 B');
    expect(formatBytes(412 * 1024)).toBe('412 KB');
    expect(formatBytes(1.24 * 1024 * 1024)).toBe('1.2 MB');
    expect(formatBytes(ATTACHMENT_MAX_BYTES)).toBe('50 MB');
  });

  it('names a generic pasted image by the time it was pasted and keeps a real name', () => {
    const now = new Date(2026, 11, 5, 14, 2, 33);
    expect(pastedFileName({ name: 'image.png', type: 'image/png' }, now)).toBe('pasted-image-20261205-140233.png');
    expect(pastedFileName({ name: '', type: 'image/jpeg' }, now)).toBe('pasted-image-20261205-140233.jpg');
    expect(pastedFileName({ name: 'error.log', type: 'text/plain' }, now)).toBe('error.log');
  });
});

describe('attachment limits and names', () => {
  it('tells images from other files by type or extension', () => {
    expect(isImageAttachment({ name: 'shot', mime: 'image/png' })).toBe(true);
    expect(isImageAttachment({ name: 'Shot.JPG' })).toBe(true);
    expect(isImageAttachment({ name: 'error.log', mime: null })).toBe(false);
  });

  it('refuses a file over a limit with the reason, before it is sent', () => {
    const empty = { count: 0, bytes: 0 };
    expect(attachmentProblem(empty, { name: 'a.txt', size: ATTACHMENT_MAX_BYTES })).toBeNull();
    expect(attachmentProblem(empty, { name: 'big.zip', size: ATTACHMENT_MAX_BYTES + 1 })).toContain('at most 50 MB');
    const full = { count: DRAFT_ATTACHMENTS_MAX_COUNT, bytes: 0 };
    expect(attachmentProblem(full, { name: 'a.txt', size: 1 })).toContain('at most 20 files');
    const heavy = { count: 4, bytes: DRAFT_ATTACHMENTS_MAX_BYTES };
    expect(attachmentProblem(heavy, { name: 'a.txt', size: 1 })).toContain('add up to at most 200 MB');
  });

  it('shows usage once there are several files', () => {
    expect(attachmentUsage([{ size: 1 }, { size: 1 }])).toBeNull();
    expect(attachmentUsage([{ size: 1024 }, { size: 1024 }, { size: 2048 }])).toBe('3 files · 4 KB of 200 MB');
  });

  it('names a draft with no text after its files', () => {
    expect(attachmentsLabel([])).toBeNull();
    expect(attachmentsLabel([attachment('a', 'shot.png')])).toBe('shot.png');
    expect(attachmentsLabel([attachment('a', 'shot.png'), attachment('b', 'x.log')])).toBe('shot.png + 1 file');
    expect(draftLabel(record('d', '  ', [attachment('a', 'shot.png')]))).toBe('shot.png');
    expect(draftLabel(record('d', 'Fix it', [attachment('a', 'shot.png')]))).toBe('Fix it');
  });

  it('takes the last part of a dropped path', () => {
    expect(baseName('C:\\Users\\me\\assets\\')).toBe('assets');
    expect(baseName('/home/me/error.log')).toBe('error.log');
  });

  it('extracts a short uppercase extension for file card badges', () => {
    expect(attachmentExtension('Snip 2026-12-06.png')).toBe('PNG');
    expect(attachmentExtension('trace.json')).toBe('JSON');
    expect(attachmentExtension('.env')).toBeNull();
    expect(attachmentExtension('Makefile')).toBeNull();
    expect(attachmentExtension('archive.tarball')).toBeNull();
  });
});

describe('the drafts list with attachments', () => {
  it('keeps a newer copy of a draft over an older one that arrives late', () => {
    const newer = { ...record('d1', 'x', [attachment('a', 'shot.png')]), updated_at: 5 };
    const stale = { ...record('d1', 'x'), updated_at: 4 };
    expect(upsertDraft([newer], stale)[0]?.attachments).toHaveLength(1);
    expect(upsertDraft([stale], newer)[0]?.attachments).toHaveLength(1);
  });

  it('adds an attachment once, advances updated_at so a stale save cannot wipe it, and removes it', () => {
    const list = [{ ...record('d1', 'x'), updated_at: 10 }, record('d2', 'y')];
    const added = { ...attachment('a', 'shot.png'), created_at: 20 };
    const once = withAttachment(list, 'd1', added);
    expect(withAttachment(once, 'd1', added)[0]?.attachments).toHaveLength(1);
    expect(once[0]?.updated_at).toBe(20);
    expect(upsertDraft(once, { ...record('d1', 'x'), updated_at: 15 })[0]?.attachments).toHaveLength(1);
    expect(once[1]?.attachments).toHaveLength(0);
    expect(withoutAttachment(once, 'd1', 'a')[0]?.attachments).toHaveLength(0);
  });

  it('offers Undo on discard only when text can be restored, and notes when attachments were removed', () => {
    expect(canRestoreDiscardedDraft(record('d1', 'fix it'))).toBe(true);
    expect(discardDraftMessage(record('d1', 'fix it'))).toBe('Draft discarded');
    expect(canRestoreDiscardedDraft(record('d1', 'fix it', [attachment('a', 'shot.png')]))).toBe(true);
    expect(discardDraftMessage(record('d1', 'fix it', [attachment('a', 'shot.png')]))).toBe(
      'Draft discarded (attachments were removed)',
    );
    expect(canRestoreDiscardedDraft(record('d1', '   ', [attachment('a', 'shot.png')]))).toBe(false);
    expect(discardDraftMessage(record('d1', '   ', [attachment('a', 'shot.png')]))).toBe('Draft discarded');
  });

  it('labels the drop indicator', () => {
    expect(attachDropLabel(1)).toBe('Attach file');
    expect(attachDropLabel(3)).toBe('Attach 3 files');
  });
});

/** The daemon's draft routes, in memory. */
class FakeApi extends ApiClient {
  readonly drafts = new Map<string, DraftRecord>();
  readonly calls: string[] = [];
  #next = 1;

  constructor() {
    super('http://eliv.test');
  }

  #clock = 100;

  override saveDraft(input: DraftInput, id?: string): Promise<DraftRecord> {
    this.calls.push(id === undefined ? 'create' : `update ${id}`);
    const draftId = id ?? `d${String(this.#next++)}`;
    const saved = {
      ...record(draftId, input.body, this.drafts.get(draftId)?.attachments),
      project_id: input.project_id,
      updated_at: this.#tick(),
    };
    this.drafts.set(draftId, saved);
    return Promise.resolve(saved);
  }

  /** What the daemon does when a file arrives: the draft holds it and counts as edited. */
  attach(draftId: string, file: DraftAttachment): void {
    const held = this.drafts.get(draftId);
    if (held === undefined) return;
    this.drafts.set(draftId, { ...held, attachments: [...held.attachments, file], updated_at: this.#tick() });
  }

  #tick(): number {
    this.#clock += 1;
    return this.#clock;
  }

  override deleteDraft(id: string): Promise<void> {
    this.calls.push(`delete ${id}`);
    this.drafts.delete(id);
    return Promise.resolve();
  }
}

function project(id: string): ProjectRecord {
  return {
    id,
    name: id,
    root_path: `/work/${id}`,
    default_profile: null,
    archived: false,
    created_at: 1,
    updated_at: 1,
    layout: null,
    base_branches: [],
    actions: [],
  };
}

function claude(): ProfilePublic {
  return {
    name: 'claude',
    harness: 'claude',
    label: 'Claude',
    binary: 'claude',
    available: true,
    hook_mode: 'ephemeral_cli',
    supports_import: false,
    supports_delegation: false,
    allow_delegation: false,
    model: null,
    effort: null,
  };
}

function setup(withProject = true): { api: FakeApi; drafts: DraftsStore; host: DraftHost } {
  const api = new FakeApi();
  const host: DraftHost = {
    projects: withProject ? [project('app')] : [],
    profiles: [claude()],
    selectedSession: undefined,
    view: 'overview',
    activeSheet: null,
    isProfileReadyForProject: () => true,
    createSession: () => Promise.reject(new Error('not in these tests')),
  };
  const drafts = new DraftsStore(api);
  drafts.openFresh(host, null);
  return { api, drafts, host };
}

describe('a draft holding files', () => {
  it('is saved with no text so files can go to it, and goes again if none arrived', async () => {
    const { api, drafts } = setup();
    const hold = await drafts.holdForAttachments();
    expect(hold?.draftId).toBe('d1');
    expect(api.calls).toEqual(['create']);
    expect(drafts.activeId).toBe('d1');
    hold?.release();
    await drafts.settled();
    expect(api.calls).toEqual(['create', 'delete d1']);
  });

  it('stays while it has files, even with its text cleared, and goes with its last file', async () => {
    const { api, drafts } = setup();
    const hold = await drafts.holdForAttachments();
    api.attach('d1', attachment('a', 'shot.png'));
    drafts.noteAttachment('d1', attachment('a', 'shot.png'));
    hold?.release();
    drafts.edit({ body: 'look' });
    drafts.edit({ body: '' });
    await drafts.settled();
    expect(api.calls).not.toContain('delete d1');
    expect(drafts.activeAttachments.map((a) => a.name)).toEqual(['shot.png']);

    drafts.dropAttachment('d1', 'a');
    await drafts.settled();
    expect(api.calls.at(-1)).toBe('delete d1');
    expect(drafts.activeAttachments).toEqual([]);
  });

  it('cannot be held without a project to save it under', async () => {
    const { drafts } = setup(false);
    expect(await drafts.holdForAttachments()).toBeNull();
  });
});

describe('a pinned empty draft', () => {
  it('is not treated as untouched when openFresh runs', async () => {
    let releaseCreate!: () => void;
    const api = new FakeApi();
    const originalSave = api.saveDraft.bind(api);
    api.saveDraft = (input, id) =>
      new Promise((resolve) => {
        releaseCreate = () => {
          void originalSave(input, id).then(resolve);
        };
      });
    const host: DraftHost = {
      projects: [project('app'), project('other')],
      profiles: [claude()],
      selectedSession: undefined,
      view: 'draft',
      activeSheet: null,
      isProfileReadyForProject: () => true,
      createSession: () => Promise.reject(new Error('not in these tests')),
    };
    const drafts = new DraftsStore(api);
    drafts.openFresh(host, 'app');
    const pendingHold = drafts.holdForAttachments();
    // Opening a fresh composer for another project while the hold is creating a draft starts a new slot instead of
    // overwriting the pinned slot's project.
    drafts.openFresh(host, 'other');
    expect(drafts.working.projectId).toBe('other');
    await Promise.resolve();
    releaseCreate();
    const hold = await pendingHold;
    expect(hold?.draftId).toBe('d1');
    expect(api.drafts.get('d1')?.project_id).toBe('app');
    hold?.release();
    await drafts.settled();
  });
});

describe('desktop drops on the composer', () => {
  it('hand over the dropped paths as they are', () => {
    const child = {};
    const box: DropTargetSurface = {
      getBoundingClientRect: () => ({ left: 0, top: 0, right: 100, bottom: 100 }),
      contains: (node) => node === child,
    };
    const win = new EventTarget();
    const dropped: (readonly string[])[] = [];
    const hovers: number[] = [];
    const stop = attachDesktopFileDrop(
      win,
      box,
      (paths) => {
        dropped.push(paths);
      },
      (count) => {
        hovers.push(count);
      },
      {
        getDevicePixelRatio: () => 1,
        elementFromPoint: () => child,
      },
    );
    const paths = ['C:\\shots\\screen shot.png', 'C:\\logs\\error.log'];
    const detail = { kind: 'drop', paths, x: 10, y: 10, scaleFactor: 1 };
    win.dispatchEvent(Object.assign(new Event(DESKTOP_FILE_DROP_EVENT), { detail }));
    stop();
    expect(dropped).toEqual([paths]);
    expect(hovers).toEqual([]);
  });
});
