import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  applyProfileVersionUpdates,
  deduplicatedUpdatableBinaries,
  findRunningUpdateForProfile,
  formatUpdateDuration,
  profileUpdateStatus,
  liveSessionsUsingBinary,
  profilesSharingBinary,
  ProfileUpdatesStore,
  upsertProfileUpdate,
  type ProfilePublic,
  type ProfileUpdatesApiHost,
  type ProfileUpdateView,
  type SessionView,
} from '$core';

function makeProfile(overrides: Partial<ProfilePublic> & { readonly name: string }): ProfilePublic {
  return {
    harness: 'claude',
    label: overrides.name,
    binary: 'claude',
    available: true,
    resolved_path: 'C:\\Users\\me\\.local\\bin\\claude.exe',
    supports_update: true,
    hook_mode: 'ephemeral_cli',
    supports_import: true,
    supports_delegation: true,
    allow_delegation: false,
    model: null,
    effort: null,
    ...overrides,
  };
}

function makeSession(id: string, profileName: string, ptyAlive: boolean): SessionView {
  return {
    id,
    project_id: 'proj-1',
    profile_name: profileName,
    harness: 'claude',
    kind: 'interactive',
    parent_session_id: null,
    title: `Session ${id}`,
    title_source: 'auto',
    status: 'working',
    cwd: 'D:\\dev\\app',
    git_branch: 'main',
    git_dirty_files: 0,
    git_insertions: 0,
    git_deletions: 0,
    native_session_id: null,
    transcript_path: null,
    exit_code: null,
    error_message: null,
    created_at: 1000,
    updated_at: 1000,
    last_activity_at: 1000,
    settled_at: null,
    pty_alive: ptyAlive,
    delegation: null,
  };
}

describe('profile-update-helpers: versions and deduplication', () => {
  it('applies version updates across shared profiles without touching unrelated entries', () => {
    const claude = makeProfile({ name: 'claude' });
    const api = makeProfile({ name: 'claude-api', version: '2.1.334' });
    const agy = makeProfile({
      name: 'agy',
      harness: 'agy',
      binary: 'agy',
      resolved_path: 'C:\\tools\\agy.exe',
      version: '1.5.21',
    });

    const next = applyProfileVersionUpdates(
      [claude, api, agy],
      [
        { name: 'claude', version: '2.1.340' },
        { name: 'claude-api', version: '2.1.340' },
      ],
    );

    expect(next[0]?.version).toBe('2.1.340');
    expect(next[1]?.version).toBe('2.1.340');
    expect(next[2]).toBe(agy);
  });

  it('deduplicates shared binaries case-insensitively and excludes shells and missing binaries', () => {
    const claude = makeProfile({ name: 'claude', version: '2.1.334' });
    const api = makeProfile({
      name: 'claude-api',
      resolved_path: 'c:/users/me/.local/bin/CLAUDE.EXE',
      version: '2.1.334',
    });
    const missing = makeProfile({ name: 'claude-pin', available: false, resolved_path: 'C:\\missing\\claude.exe' });
    const shell = makeProfile({
      name: 'shell',
      harness: 'shell',
      binary: 'pwsh',
      resolved_path: 'C:\\Program Files\\PowerShell\\7\\pwsh.exe',
      supports_update: false,
    });

    const groups = deduplicatedUpdatableBinaries([claude, api, missing, shell]);
    expect(groups).toHaveLength(1);
    expect(groups[0]?.profiles.map((p) => p.name)).toEqual(['claude', 'claude-api']);
    expect(groups[0]?.version).toBe('2.1.334');
    expect(profilesSharingBinary([claude, api, shell], claude).map((p) => p.name)).toEqual(['claude', 'claude-api']);
  });
});

describe('profile-update-helpers: live runs and durations', () => {
  it('matches running updates and live sessions across shared binaries', () => {
    const claude = makeProfile({ name: 'claude' });
    const api = makeProfile({ name: 'claude-api' });
    const run: ProfileUpdateView = {
      run_id: 'upd-1',
      pty_id: 'upd-pty-1',
      profile_name: 'claude-api',
      profile_label: 'Claude API',
      harness: 'claude',
      binary_path: 'C:\\Users\\me\\.local\\bin\\claude.exe',
      shared_profiles: ['claude', 'claude-api'],
      command_display: 'claude update',
      state: 'running',
      version_before: '2.1.334',
      started_at: 1000,
    };

    expect(findRunningUpdateForProfile([run], claude)?.run_id).toBe('upd-1');
    expect(findRunningUpdateForProfile([{ ...run, state: 'succeeded' }], claude)).toBeUndefined();

    const live = [
      makeSession('s1', 'claude', true),
      makeSession('s2', 'claude-api', false),
      makeSession('s3', 'agy', true),
    ];
    const affected = liveSessionsUsingBinary(live, [claude, api], run.binary_path, run.shared_profiles);
    expect(affected.map((s) => s.id)).toEqual(['s1']);
  });

  it('formats elapsed update durations cleanly', () => {
    expect(formatUpdateDuration(1000, 5200, 9000)).toBe('4.2s');
    expect(formatUpdateDuration(0, 125_000, 125_000)).toBe('2m 5s');
  });
});

function makeRun(overrides?: Partial<ProfileUpdateView>): ProfileUpdateView {
  return {
    run_id: 'upd-1',
    pty_id: 'upd-pty-1',
    profile_name: 'claude',
    profile_label: 'Claude Code',
    harness: 'claude',
    binary_path: 'C:\\Users\\me\\.local\\bin\\claude.exe',
    shared_profiles: ['claude'],
    command_display: 'claude update',
    state: 'running',
    version_before: '2.1.334',
    started_at: 1000,
    ...overrides,
  };
}

describe('updater results', () => {
  it('shows cleanup warnings even when exit and version probes look successful', () => {
    const clean = makeRun({ state: 'succeeded', exit_code: 0, version_after: '2.1.334' });
    const warning = { ...clean, warning: 'Cleanup failed' };
    expect(profileUpdateStatus(clean).label).toBe('Up to date');
    expect(profileUpdateStatus(warning).tone).toBe('warn');
    expect(profileUpdateStatus({ ...warning, version_after: '2.1.335' }).tone).toBe('warn');
    expect(profileUpdateStatus({ ...warning, state: 'failed' }).tone).toBe('fail');
    expect(profileUpdateStatus({ ...warning, state: 'cancelled' }).label).toBe('Cancelled');
    expect(upsertProfileUpdate([warning], clean)[0]?.warning).toBe(warning.warning);
  });
});

interface RefreshResp {
  readonly versions: Readonly<Record<string, string | null>>;
  readonly probing: readonly string[];
}

function makeStubApi(refreshVersions: () => Promise<RefreshResp>): ProfileUpdatesApiHost {
  return {
    profileUpdates: {
      refreshVersions,
      start: () => Promise.resolve(makeRun()),
      cancel: () => Promise.resolve(makeRun({ state: 'cancelled' })),
      dismiss: () => Promise.resolve(),
    },
  };
}

describe('profile-update-helpers: monotonic upsert', () => {
  it('prevents late running HTTP responses from regressing terminal runs', () => {
    const running = makeRun();
    const finished = makeRun({ state: 'succeeded', exit_code: 0, finished_at: 2500, version_after: '2.1.340' });

    const afterFinish = upsertProfileUpdate([running], finished);
    expect(afterFinish[0]?.state).toBe('succeeded');
    expect(afterFinish[0]?.version_after).toBe('2.1.340');
    expect(upsertProfileUpdate(afterFinish, running)[0]).toEqual(finished);
  });
});

describe('ProfileUpdatesStore: refresh races', () => {
  it('keeps WS versions arriving during refreshVersions and removes completed probes', async () => {
    let resolveRefresh!: (val: RefreshResp) => void;
    const store = new ProfileUpdatesStore(
      makeStubApi(
        () =>
          new Promise<RefreshResp>((resolve) => {
            resolveRefresh = resolve;
          }),
      ),
    );
    const host = {
      profiles: [
        makeProfile({ name: 'claude' }),
        makeProfile({ name: 'agy', harness: 'agy', binary: 'agy', resolved_path: 'C:\\tools\\agy.exe' }),
      ],
    };

    const req = store.refreshVersions(host, true);
    store.applyEvent(host, { type: 'profile.versions_updated', updates: [{ name: 'claude', version: '2.1.340' }] });
    resolveRefresh({ versions: { claude: null, agy: null }, probing: ['claude', 'agy'] });
    await req;

    expect(host.profiles.find((p) => p.name === 'claude')?.version).toBe('2.1.340');
    expect(store.isProbing('claude')).toBe(false);
    expect(store.isProbing('agy')).toBe(true);
    expect(store.applyEvent(host, { type: 'profile.removed', name: 'agy' })).toBe(false);
    expect(store.isProbing('agy')).toBe(false);
  });
});

describe('ProfileUpdatesStore: probing cleanup', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it('clears stranded probingNames on safety expiry and on reset', async () => {
    vi.useFakeTimers();
    const store = new ProfileUpdatesStore(
      makeStubApi(() => Promise.resolve({ versions: { claude: '2.1.340' }, probing: ['claude'] })),
    );
    const host = { profiles: [makeProfile({ name: 'claude' })] };

    await store.refreshVersions(host, true);
    expect(store.isProbing('claude')).toBe(true);
    vi.advanceTimersByTime(6000);
    expect(store.isProbing('claude')).toBe(false);

    await store.refreshVersions(host, true);
    expect(store.isProbing('claude')).toBe(true);
    store.reset([]);
    expect(store.probingNames.size).toBe(0);
  });
});

describe('ProfileUpdatesStore: background notifications', () => {
  it('notifies once when a backgrounded run transitions from running to finished', () => {
    const store = new ProfileUpdatesStore(makeStubApi(() => Promise.resolve({ versions: {}, probing: [] })));
    const host = { profiles: [makeProfile({ name: 'claude' })] };
    const notified: ProfileUpdateView[] = [];
    store.setBackgroundFinishHandler((run) => {
      notified.push(run);
    });

    const running = makeRun({ run_id: 'upd-bg', pty_id: 'upd-pty-bg' });
    store.applyEvent(host, { type: 'profile.update_changed', update: running });
    store.openRun(running.run_id);
    void store.closeOrDismiss(running.run_id);
    expect(store.activeRunId).toBeNull();

    store.applyEvent(host, {
      type: 'profile.update_changed',
      update: { ...running, state: 'failed', exit_code: 1, finished_at: 2000 },
    });
    expect(notified).toHaveLength(1);
    expect(notified[0]?.state).toBe('failed');

    store.applyEvent(host, {
      type: 'profile.update_changed',
      update: { ...running, state: 'failed', exit_code: 1, finished_at: 2000, version_after: '2.1.334' },
    });
    expect(notified).toHaveLength(1);
  });
});
