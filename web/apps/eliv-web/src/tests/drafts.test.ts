/* oxlint-disable prefer-readonly-parameter-types -- fakes stand in for the live API client and workbench */
import { describe, expect, it } from 'vitest';
import {
  ApiClient,
  defaultProfileFor,
  draftLabel,
  DraftsStore,
  filterDrafts,
  initialWorking,
  UNTITLED_DRAFT,
  upsertDraft,
  type CreateSessionInput,
  type DraftHost,
  type DraftInput,
  type DraftRecord,
  type ProfilePublic,
  type ProjectRecord,
  type SessionView,
} from '$core';

function project(id: string, defaultProfile: string | null = null): ProjectRecord {
  return {
    id,
    name: id.toUpperCase(),
    root_path: `/work/${id}`,
    default_profile: defaultProfile,
    archived: false,
    created_at: 1,
    updated_at: 1,
    layout: null,
    base_branches: [],
    actions: [],
  };
}

function profile(name: string, harness: ProfilePublic['harness'], available = true): ProfilePublic {
  return {
    name,
    harness,
    label: name,
    binary: name,
    available,
    hook_mode: harness === 'codex' ? 'none' : harness === 'agy' ? 'project_local' : 'ephemeral_cli',
    supports_import: false,
    supports_delegation: false,
    allow_delegation: false,
    model: null,
    effort: null,
  };
}

function record(id: string, body: string, updatedAt: number, projectId = 'app'): DraftRecord {
  return {
    id,
    project_id: projectId,
    profile_name: 'claude',
    model: null,
    effort: null,
    cwd: null,
    body,
    editor_state: null,
    created_at: updatedAt,
    updated_at: updatedAt,
    attachments: [],
  };
}

/** The daemon's draft routes, in memory. A save can be held back to stand for one still on its way. */
class FakeApi extends ApiClient {
  readonly drafts = new Map<string, DraftRecord>();
  readonly calls: string[] = [];
  release: (() => void) | null = null;
  holdNext = false;
  #next = 1;

  constructor() {
    super('http://eliv.test');
  }

  override async saveDraft(input: DraftInput, id?: string): Promise<DraftRecord> {
    this.calls.push(id === undefined ? 'create' : `update ${id}`);
    if (this.holdNext) {
      this.holdNext = false;
      await new Promise<void>((resolve) => {
        this.release = resolve;
      });
    }
    if (id !== undefined && !this.drafts.has(id)) throw new Error(`Draft ${id} not found`);
    const draftId = id ?? `d${String(this.#next++)}`;
    const saved: DraftRecord = {
      id: draftId,
      project_id: input.project_id,
      profile_name: input.profile,
      model: input.model,
      effort: input.effort,
      cwd: input.cwd,
      body: input.body,
      editor_state: input.editor_state,
      created_at: 1,
      updated_at: 1000 + this.calls.length,
      attachments: this.drafts.get(draftId)?.attachments ?? [],
    };
    this.drafts.set(draftId, saved);
    return saved;
  }

  override deleteDraft(id: string): Promise<void> {
    this.calls.push(`delete ${id}`);
    this.drafts.delete(id);
    return Promise.resolve();
  }
}

function session(id: string, input: CreateSessionInput): SessionView {
  return {
    id,
    project_id: input.project_id,
    profile_name: input.profile,
    harness: 'claude',
    kind: 'interactive',
    parent_session_id: null,
    title: input.prompt ?? 'session',
    title_source: 'auto',
    status: 'idle',
    cwd: '/work',
    git_branch: null,
    git_dirty_files: null,
    git_insertions: null,
    git_deletions: null,
    native_session_id: null,
    transcript_path: null,
    exit_code: null,
    error_message: null,
    created_at: 1,
    updated_at: 1,
    last_activity_at: 1,
    settled_at: null,
    pty_alive: true,
    delegation: null,
  };
}

interface FakeHost extends DraftHost {
  readonly started: CreateSessionInput[];
  failWith: string | null;
}

/** Two projects (`app` defaults to Pi) and three profiles, of which Antigravity is not ready anywhere. */
function fakeHost(): FakeHost {
  const host: FakeHost = {
    projects: [project('app', 'pi'), project('lib')],
    profiles: [profile('claude', 'claude'), profile('pi', 'pi'), profile('agy', 'agy'), profile('codex', 'codex')],
    selectedSession: undefined,
    view: 'overview',
    activeSheet: 'rail',
    started: [],
    failWith: null,
    isProfileReadyForProject: (_projectId, candidate) => candidate.available && candidate.harness !== 'agy',
    createSession: (input) => {
      if (host.failWith !== null) return Promise.reject(new Error(host.failWith));
      host.started.push(input);
      host.view = 'terminal';
      return Promise.resolve(session(input.draft_id ?? 'new', input));
    },
  };
  return host;
}

function setup(): { api: FakeApi; host: FakeHost; drafts: DraftsStore } {
  const api = new FakeApi();
  return { api, host: fakeHost(), drafts: new DraftsStore(api) };
}

function nameOf(id: string): string | undefined {
  return { app: 'Storefront', lib: 'Toolkit' }[id];
}

describe('a new draft', () => {
  it('starts in the project asked for with that project`s ready profile', () => {
    const host = fakeHost();
    expect(initialWorking(host, null)).toMatchObject({ projectId: 'app', profile: 'pi', body: '' });
    expect(initialWorking(host, 'lib')).toMatchObject({ projectId: 'lib', profile: 'claude' });
    expect(initialWorking(host, 'gone').projectId).toBe('app');
    // A default that is not ready here gives way to the first profile that is.
    expect(defaultProfileFor(host, project('x', 'agy'))).toBe('claude');
  });

  it('opens the composer and reuses an untouched one', () => {
    const { host, drafts } = setup();
    drafts.openFresh(host, null);
    expect(host.view).toBe('draft');
    expect(host.activeSheet).toBeNull();
    const opened = drafts.openSeq;
    drafts.openFresh(host, 'lib');
    expect(drafts.working.projectId).toBe('lib');
    expect(drafts.openSeq).toBe(opened);
  });
});

describe('saving', () => {
  it('keeps a draft on the daemon only while it has text', async () => {
    const { api, host, drafts } = setup();
    drafts.openFresh(host, null);
    await drafts.settled();
    expect(api.calls).toEqual([]);

    drafts.edit({ body: 'fix the tests' });
    await drafts.settled();
    expect(drafts.activeId).toBe('d1');
    expect(drafts.list.map((d) => d.body)).toEqual(['fix the tests']);

    drafts.edit({ body: 'fix the flaky tests', model: 'opus' });
    await drafts.settled();
    expect(api.drafts.get('d1')).toMatchObject({ body: 'fix the flaky tests', model: 'opus' });

    drafts.edit({ body: '  ' });
    await drafts.settled();
    expect(api.calls).toEqual(['create', 'update d1', 'delete d1']);
    expect(drafts.activeId).toBeNull();
    expect(drafts.list).toEqual([]);
    // The choices stay in the composer for whatever is written next.
    expect(drafts.working.model).toBe('opus');
  });
});

describe('saving around other drafts', () => {
  it('saves what is in the composer when another draft takes its place', async () => {
    const { api, host, drafts } = setup();
    api.drafts.set('old', record('old', 'earlier', 5));
    drafts.reset([record('old', 'earlier', 5)]);
    drafts.openFresh(host, null);
    drafts.edit({ body: 'half a thought' });
    drafts.open(host, 'old');
    expect(drafts.working.body).toBe('earlier');
    expect(drafts.activeId).toBe('old');
    await drafts.settled();
    expect(api.drafts.get('d1')?.body).toBe('half a thought');
    expect(drafts.list.map((d) => d.id)).toEqual(['d1', 'old']);
  });

  it('creates the draft again when it was removed on the daemon', async () => {
    const { api, host, drafts } = setup();
    drafts.openFresh(host, null);
    drafts.edit({ body: 'one' });
    await drafts.settled();
    api.drafts.clear();
    drafts.edit({ body: 'one two' });
    await drafts.settled();
    expect(drafts.saveFailed).toBe(true);
    drafts.edit({ body: 'one two three' });
    await drafts.settled();
    expect(drafts.saveFailed).toBe(false);
    expect(api.drafts.get(drafts.activeId ?? '')?.body).toBe('one two three');
  });
});

describe('sending', () => {
  it('keeps reasoning effort when switching to Codex and sends the chosen model with the draft', async () => {
    const { host, drafts } = setup();
    drafts.openFresh(host, 'lib');
    drafts.edit({ effort: 'high' });
    drafts.setProfile(host, 'codex');
    drafts.edit({ model: 'gpt-5.4', body: 'Make a plan' });
    await drafts.send(host);
    expect(host.started[0]).toMatchObject({
      profile: 'codex',
      model: 'gpt-5.4',
      effort: 'high',
      prompt: 'Make a plan',
    });
  });
  it('starts the session with the text and the draft it came from, then starts over', async () => {
    const { host, drafts } = setup();
    drafts.openFresh(host, 'lib');
    drafts.edit({ body: ' fix it \n', model: 'opus', cwd: ' sub ' });
    await drafts.settled();
    await drafts.send(host);
    expect(host.started).toEqual([
      { project_id: 'lib', profile: 'claude', model: 'opus', cwd: 'sub', prompt: 'fix it', draft_id: 'd1' },
    ]);
    expect(drafts.list).toEqual([]);
    expect(drafts.working).toMatchObject({ projectId: 'lib', profile: 'claude', model: 'opus', body: '', cwd: '' });
    expect(drafts.activeId).toBeNull();
  });

  it('waits for a save on its way, so the draft is named and not left behind', async () => {
    const { api, host, drafts } = setup();
    drafts.openFresh(host, null);
    api.holdNext = true;
    drafts.edit({ body: 'quick' });
    const saving = drafts.settled();
    const sending = drafts.send(host);
    await Promise.resolve();
    expect(host.started).toEqual([]);
    api.release?.();
    await Promise.all([saving, sending]);
    expect(host.started[0]).toMatchObject({ prompt: 'quick', draft_id: 'd1' });
  });
});

describe('sending without text, or without luck', () => {
  it('opens a bare terminal when there is no text', async () => {
    const { host, drafts } = setup();
    drafts.openFresh(host, null);
    await drafts.send(host);
    expect(host.started).toEqual([{ project_id: 'app', profile: 'pi' }]);
  });

  it('keeps the text and says why when the session does not start', async () => {
    const { host, drafts } = setup();
    host.failWith = 'Pi is not installed';
    drafts.openFresh(host, null);
    drafts.edit({ body: 'fix it' });
    await drafts.send(host);
    expect(drafts.error).toBe('Pi is not installed');
    expect(drafts.working.body).toBe('fix it');
    expect(drafts.sending).toBe(false);
    await drafts.settled();
    expect(drafts.list.map((d) => d.body)).toEqual(['fix it']);
  });
});

describe('discarding', () => {
  it('removes the draft, empties the composer and can put it back', async () => {
    const { api, host, drafts } = setup();
    drafts.openFresh(host, null);
    drafts.edit({ body: 'not this' });
    await drafts.settled();
    const removed = await drafts.discardActive();
    expect(removed?.body).toBe('not this');
    expect(drafts.working.body).toBe('');
    expect(api.drafts.size).toBe(0);
    if (removed === null) throw new Error('nothing was removed');
    const restored = await drafts.restore(removed);
    expect(drafts.list.map((d) => d.id)).toEqual([restored.id]);
  });

  it('leaves nothing behind when the first save was still on its way', async () => {
    const { api, host, drafts } = setup();
    drafts.openFresh(host, null);
    api.holdNext = true;
    drafts.edit({ body: 'never mind' });
    const saving = drafts.settled();
    await drafts.discardActive();
    api.release?.();
    await saving;
    await drafts.settled();
    expect(api.drafts.size).toBe(0);
    expect(drafts.list).toEqual([]);
  });
});

describe('events from the daemon', () => {
  it('update the list, and start the composer over when its draft went elsewhere', async () => {
    const { host, drafts } = setup();
    drafts.openFresh(host, null);
    drafts.edit({ body: 'mine' });
    await drafts.settled();
    expect(drafts.applyEvent({ type: 'draft.upsert', draft: record('other', 'theirs', 5000) })).toBe(true);
    expect(drafts.list.map((d) => d.id)).toEqual(['other', 'd1']);
    expect(drafts.applyEvent({ type: 'sessions.refresh' })).toBe(false);

    const opened = drafts.openSeq;
    drafts.applyEvent({ type: 'draft.removed', draft_id: 'd1', session_id: 'd1' });
    expect(drafts.list.map((d) => d.id)).toEqual(['other']);
    expect(drafts.working.body).toBe('');
    expect(drafts.openSeq).toBe(opened + 1);
  });

  it('keep the text as unsaved when a reconnect no longer lists its draft', async () => {
    const { host, drafts } = setup();
    drafts.openFresh(host, null);
    drafts.edit({ body: 'mine' });
    await drafts.settled();
    drafts.reset([]);
    expect(drafts.activeId).toBeNull();
    expect(drafts.working.body).toBe('mine');
    await drafts.settled();
    expect(drafts.list.map((d) => d.body)).toEqual(['mine']);
  });
});

describe('the rail`s drafts', () => {
  const list = [record('a', '## Fix **auth**', 3), record('b', '', 2, 'lib'), record('c', 'tidy docs', 1, 'lib')];

  it('are named after their text', () => {
    expect(list.map((d) => draftLabel(d))).toEqual(['Fix auth', UNTITLED_DRAFT, 'tidy docs']);
  });

  it('follow the project filter and the search box', () => {
    expect(filterDrafts(list, 'lib', '', nameOf).map((d) => d.id)).toEqual(['b', 'c']);
    expect(filterDrafts(list, null, 'AUTH', nameOf).map((d) => d.id)).toEqual(['a']);
    expect(filterDrafts(list, null, 'toolkit', nameOf).map((d) => d.id)).toEqual(['b', 'c']);
  });

  it('stay newest first as they are saved', () => {
    expect(upsertDraft(list, record('c', 'tidy docs now', 9)).map((d) => d.id)).toEqual(['c', 'a', 'b']);
  });
});
