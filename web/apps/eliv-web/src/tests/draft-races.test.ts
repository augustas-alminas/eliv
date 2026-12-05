/* oxlint-disable prefer-readonly-parameter-types -- fakes stand in for the live API client and workbench */
import { describe, expect, it } from 'vitest';
import {
  ApiClient,
  DraftsStore,
  draftTitle,
  initialWorking,
  pickDraftHeading,
  profileForProjectSwitch,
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

function profile(name: string, harness: ProfilePublic['harness']): ProfilePublic {
  return {
    name,
    harness,
    label: name,
    binary: name,
    available: true,
    hook_mode: 'ephemeral_cli',
    supports_import: false,
    supports_delegation: false,
    allow_delegation: false,
    model: null,
    effort: null,
  };
}

function record(id: string, body: string, updatedAt: number): DraftRecord {
  return {
    id,
    project_id: 'lib',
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

class FakeApi extends ApiClient {
  readonly drafts = new Map<string, DraftRecord>();
  release: (() => void) | null = null;
  holdNext = false;
  #next = 1;

  constructor() {
    super('http://eliv.test');
  }

  override async saveDraft(input: DraftInput, id?: string): Promise<DraftRecord> {
    if (this.holdNext) {
      this.holdNext = false;
      await new Promise<void>((resolve) => {
        this.release = resolve;
      });
    }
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
      updated_at: 1000 + this.#next,
      attachments: this.drafts.get(draftId)?.attachments ?? [],
    };
    this.drafts.set(draftId, saved);
    return saved;
  }

  override deleteDraft(id: string): Promise<void> {
    this.drafts.delete(id);
    return Promise.resolve();
  }
}

function stubSession(input: CreateSessionInput): SessionView {
  return {
    id: input.draft_id ?? 'new',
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

interface RaceHost extends DraftHost {
  readonly started: CreateSessionInput[];
  selectedSession: SessionView | undefined;
  beforeCreate?: (input: CreateSessionInput) => Promise<void> | void;
}

function setup(): { api: FakeApi; host: RaceHost; drafts: DraftsStore } {
  const api = new FakeApi();
  const host: RaceHost = {
    projects: [project('app', 'pi'), project('lib')],
    profiles: [profile('claude', 'claude'), profile('pi', 'pi')],
    selectedSession: undefined,
    view: 'overview',
    activeSheet: null,
    started: [],
    isProfileReadyForProject: () => true,
    createSession: async (input) => {
      await host.beforeCreate?.(input);
      host.started.push(input);
      host.view = 'terminal';
      return stubSession(input);
    },
  };
  return { api, host, drafts: new DraftsStore(api) };
}

describe('draft titles and headings', () => {
  it('names a draft after its first meaningful line without Markdown marks', () => {
    expect(draftTitle('Fix the flaky test\nmore')).toBe('Fix the flaky test');
    expect(draftTitle('\n\n## Refactor **auth**')).toBe('Refactor auth');
    expect(draftTitle('- look at `src/main.rs`')).toBe('look at src/main.rs');
    expect(draftTitle('1. first step')).toBe('first step');
    expect(draftTitle('---\n> quoted ask')).toBe('quoted ask');
    expect(draftTitle('   \n***')).toBeNull();
    expect(draftTitle('word '.repeat(40))?.endsWith('...')).toBe(true);
  });

  it('varies the composer heading by time of day and avoids immediate repeats', () => {
    const morning = pickDraftHeading(9, undefined, () => 0.99);
    const late = pickDraftHeading(2, undefined, () => 0.99);
    expect(morning).not.toBe(late);
    const next = pickDraftHeading(9, morning, () => 0.99);
    expect(next).not.toBe(morning);
  });
});

describe('send races', () => {
  it('clears cwd even when draft.removed arrives before createSession resolves', async () => {
    const { host, drafts } = setup();
    drafts.openFresh(host, 'lib');
    drafts.edit({ body: 'fix it', cwd: 'sub' });
    await drafts.settled();
    host.beforeCreate = (input) => {
      drafts.applyEvent({ type: 'draft.removed', draft_id: input.draft_id ?? '', session_id: 'd1' });
    };
    await drafts.send(host);
    expect(drafts.working.body).toBe('');
    expect(drafts.working.cwd).toBe('');
  });

  it('persists a brand-new Pi draft before sending so an early exit never loses it', async () => {
    const { host, drafts } = setup();
    drafts.openFresh(host, 'app');
    drafts.edit({ body: 'quick pi task' });
    await drafts.send(host);
    expect(host.started[0]).toMatchObject({ profile: 'pi', prompt: 'quick pi task', draft_id: 'd1' });
  });
});

describe('in-flight edit and discard races', () => {
  it('ignores edits while a send is in flight', async () => {
    const { host, drafts } = setup();
    drafts.openFresh(host, 'lib');
    drafts.edit({ body: 'original' });
    await drafts.settled();
    let finish: (() => void) | undefined;
    host.beforeCreate = () =>
      new Promise<void>((resolve) => {
        finish = resolve;
      });
    const sending = drafts.send(host);
    await Promise.resolve();
    drafts.edit({ body: 'edited mid-send' });
    expect(drafts.working.body).toBe('original');
    finish?.();
    await sending;
    expect(host.started[0]?.prompt).toBe('original');
  });

  it('does not resurrect a draft discarded while its background save was in flight', async () => {
    const { api, host, drafts } = setup();
    api.drafts.set('d2', record('d2', 'second', 5));
    drafts.reset([record('d2', 'second', 5)]);
    drafts.openFresh(host, 'lib');
    drafts.edit({ body: 'first' });
    await drafts.settled();
    api.holdNext = true;
    drafts.edit({ body: 'first updated' });
    drafts.open(host, 'd2');
    const discarding = drafts.discard('d1');
    await Promise.resolve();
    api.release?.();
    await discarding;
    await drafts.settled();
    expect(drafts.list.map((d) => d.id)).toEqual(['d2']);
    expect(api.drafts.has('d1')).toBe(false);
  });
});

describe('project and default-profile selection', () => {
  it('picks the active session project, else last used, else most recently active session', () => {
    const { host } = setup();
    const sApp = { ...stubSession({ project_id: 'app', profile: 'claude' }), last_activity_at: 10 };
    const sLib = { ...stubSession({ project_id: 'lib', profile: 'pi' }), last_activity_at: 20 };

    expect(initialWorking({ ...host, selectedSession: sLib, lastProjectId: 'app' }, null)).toMatchObject({
      projectId: 'lib',
      profile: 'claude',
    });
    expect(initialWorking({ ...host, lastProjectId: 'lib', sessions: [sApp] }, null)).toMatchObject({
      projectId: 'lib',
      profile: 'claude',
    });
    expect(initialWorking({ ...host, lastProjectId: null, sessions: [sApp, sLib] }, null)).toMatchObject({
      projectId: 'lib',
      profile: 'claude',
    });
  });

  it('refreshes an untouched composer when returning from another session and honors explicit project defaults', () => {
    const { host, drafts } = setup();
    drafts.openFresh(host, 'app');
    expect(drafts.working).toMatchObject({ projectId: 'app', profile: 'pi' });

    host.view = 'terminal';
    host.selectedSession = stubSession({ project_id: 'lib', profile: 'pi' });
    drafts.openFresh(host, null);
    expect(drafts.working).toMatchObject({ projectId: 'lib', profile: 'claude' });

    expect(profileForProjectSwitch(host, 'app', 'claude')).toBe('pi');
    expect(profileForProjectSwitch(host, 'lib', 'pi')).toBe('pi');
    drafts.edit({ model: 'opus' });
    drafts.setProject(host, 'app');
    expect(drafts.working).toMatchObject({ projectId: 'app', profile: 'pi', model: '' });
  });
});
