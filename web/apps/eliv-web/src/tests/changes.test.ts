/* oxlint-disable prefer-readonly-parameter-types -- maps over plain test fixtures */
import { describe, expect, it } from 'vitest';
import {
  branchAddsInfo,
  groupByTask,
  patchSessionUi,
  projectRelativePath,
  repoDisplayName,
  SessionActivityStore,
  sessionUiFromServer,
  sessionUiPatchToServer,
  trailingDir,
  type DiffMode,
  type SessionActivityApi,
  type SessionChangesResponse,
  type SessionUiMap,
} from '$core';

function makeChangesResponse(sessionId: string, mode: DiffMode): SessionChangesResponse {
  return {
    session_id: sessionId,
    cwd: '/work/ws',
    layout: 'wrapper',
    mode,
    repos: [],
    total_files: 0,
    total_insertions: 0,
    total_deletions: 0,
  };
}

function makeFakeApi(
  calls: { readonly sid: string; readonly mode: DiffMode | undefined }[],
  defaultMode: DiffMode = 'branch',
): SessionActivityApi {
  return {
    listSessionRepos: () => Promise.resolve([]),
    getSessionChanges: (sid: string, mode?: DiffMode) => {
      calls.push({ sid, mode });
      return Promise.resolve(makeChangesResponse(sid, mode ?? defaultMode));
    },
    addSessionRepo: (_sid: string, path: string) => Promise.resolve({ repo_root: path, label: path }),
  };
}

describe('groupByTask', () => {
  it('groups repos under their task in first-appearance order, untasked repos together after every task', () => {
    const repos = [
      { name: 'docs', task: null },
      { name: 'engine', task: 'billing' },
      { name: 'cli', task: 'billing' },
      { name: 'desktop', task: 'auth' },
    ];
    expect(groupByTask(repos).map((g) => [g.task, g.items.map((r) => r.name)])).toEqual([
      ['billing', ['engine', 'cli']],
      ['auth', ['desktop']],
      [null, ['docs']],
    ]);
  });
});

describe('repo names and branches in Changes', () => {
  it('names a repo by its folder under a task heading, else by its label without the container folder', () => {
    expect(repoDisplayName('worktrees/billing/cedar-engine', 'billing')).toBe('cedar-engine');
    expect(repoDisplayName('repos/handbook', null)).toBe('repos/handbook'.replace('repos/', ''));
    expect(repoDisplayName('eliv', null)).toBe('eliv');
  });

  it("hides a task's own branch under its heading and keeps any other branch", () => {
    expect(branchAddsInfo('feat/billing', 'billing')).toBe(false);
    expect(branchAddsInfo('billing', 'billing')).toBe(false);
    expect(branchAddsInfo('feature/other', 'billing')).toBe(true);
    expect(branchAddsInfo('main', null)).toBe(true);
    expect(branchAddsInfo(null, null)).toBe(false);
  });
});

describe('path helpers', () => {
  it('keeps the folders nearest a file, which tell siblings apart', () => {
    expect(trailingDir('.claude/skills/lint')).toBe('…/skills/lint');
    expect(trailingDir('.claude\\skills\\deploy')).toBe('…/skills/deploy');
    expect(trailingDir('docs')).toBe('docs');
    expect(trailingDir('a/b')).toBe('a/b');
  });

  it('reads a path relative to the project root, case-insensitively', () => {
    expect(projectRelativePath('C:\\workspace\\North', 'C:/workspace/north')).toBe('');
    expect(projectRelativePath('C:/workspace/North/worktrees/billing/engine', 'C:\\workspace\\North\\')).toBe(
      'worktrees/billing/engine',
    );
    expect(projectRelativePath('E:/elsewhere', 'C:/workspace/North')).toBeNull();
  });
});

describe('per-session changes_mode serialization', () => {
  it('maps changes_mode between server payloads and SessionUiState', () => {
    const parsed = sessionUiFromServer({
      preview_open: false,
      preview_wide: false,
      changes_mode: 'working',
      touched_at: 10,
    });
    expect(parsed.changesMode).toBe('working');
    expect(sessionUiPatchToServer({ changesMode: 'branch' })).toEqual({ changes_mode: 'branch' });

    const unset = sessionUiFromServer({
      preview_open: false,
      preview_wide: false,
      changes_mode: null,
      touched_at: 11,
    });
    expect(unset.changesMode).toBeUndefined();
  });
});

describe('SessionActivityStore changes mode memory', () => {
  it('remembers each session choice across session switches and persists before loading', async () => {
    const calls: { readonly sid: string; readonly mode: DiffMode | undefined }[] = [];
    const order: string[] = [];
    let uiMap: SessionUiMap = {};
    const store = new SessionActivityStore(makeFakeApi(calls));
    store.bindPersist((sid, mode) => {
      order.push(`persist:${sid}:${mode}`);
      uiMap = patchSessionUi(uiMap, sid, { changesMode: mode });
      return Promise.resolve();
    });

    store.bindSession('s1', uiMap.s1?.changesMode);
    await store.loadChanges('s1');
    expect(store.mode).toBe('branch');

    await store.setMode('s1', 'working');
    expect(store.mode).toBe('working');
    expect(uiMap.s1?.changesMode).toBe('working');
    expect(order).toEqual(['persist:s1:working']);
    expect(calls.at(-1)).toEqual({ sid: 's1', mode: 'working' });

    store.bindSession('s2', uiMap.s2?.changesMode);
    expect(store.mode).toBeNull();
    await store.loadChanges('s2');
    expect(store.mode).toBe('branch');

    store.bindSession('s1', uiMap.s1?.changesMode);
    expect(store.mode).toBe('working');
    await store.loadChanges('s1');
    expect(calls.at(-1)).toEqual({ sid: 's1', mode: 'working' });
  });
});

describe('SessionActivityStore mode switch races and remote sync', () => {
  it('ignores stale mode load after switching sessions during persist and syncs remote mode updates', async () => {
    const calls: { readonly sid: string; readonly mode: DiffMode | undefined }[] = [];
    let releasePersist: (() => void) | undefined;
    const store = new SessionActivityStore(makeFakeApi(calls));
    store.bindPersist(
      () =>
        new Promise<void>((resolve) => {
          releasePersist = resolve;
        }),
    );

    store.bindSession('s1');
    const pending = store.setMode('s1', 'working');
    store.bindSession('s2', 'branch');
    releasePersist?.();
    await pending;
    expect(store.mode).toBe('branch');
    expect(calls).toEqual([]);

    await store.loadChanges('s2');
    expect(calls).toHaveLength(1);
    store.syncMode('s2', 'branch');
    expect(calls).toHaveLength(1);
    store.syncMode('s2', 'working');
    expect(store.mode).toBe('working');
    expect(calls).toHaveLength(2);
    expect(calls[1]).toEqual({ sid: 's2', mode: 'working' });
  });
});
