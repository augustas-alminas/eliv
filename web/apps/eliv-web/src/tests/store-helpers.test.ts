import { describe, expect, it } from 'vitest';
import {
  delegationStatePresentation,
  filterSessionsByQuery,
  groupIdleByProject,
  isActiveChild,
  orderChildren,
  projectMonogram,
  projectTone,
  resolveTerminalKeyOverride,
  selectDelegatedSessions,
  selectFlatSessions,
  selectMountedTerminals,
  selectSettledSessions,
  selectWaitingSessions,
  prChecksTone,
  primaryPullRequest,
  sessionWorkLabel,
  sessionWorkLine,
  settleActionFor,
  summarizeChildCounts,
  touchRecent,
  type DelegationSummary,
  type ProjectRecord,
  type SessionView,
} from '$core';

function makeDelegation(overrides: Partial<DelegationSummary> = {}): DelegationSummary {
  return {
    state: 'running',
    prompt: 'Check tests',
    result_summary: null,
    last_message: null,
    replied_seq: null,
    queued_messages: 0,
    user_stepped_in: false,
    started_at: 1000,
    finished_at: null,
    ...overrides,
  };
}

function makeSession(overrides: Partial<SessionView>): SessionView {
  return {
    id: 's1',
    project_id: 'p1',
    profile_name: 'claude',
    harness: 'claude',
    kind: 'interactive',
    parent_session_id: null,
    title: 'Session',
    title_source: 'auto',
    status: 'settled',
    cwd: '/tmp/p1',
    git_branch: 'master',
    git_dirty_files: null,
    git_insertions: null,
    git_deletions: null,
    native_session_id: null,
    transcript_path: null,
    exit_code: null,
    error_message: null,
    created_at: 1000,
    updated_at: 1000,
    last_activity_at: 1000,
    settled_at: 1000,
    pty_alive: false,
    delegation: null,
    ...overrides,
  };
}

describe('selectSettledSessions', () => {
  it('sorts settled sessions by newest last_activity_at even when settled_at is reversed', () => {
    const oldest = makeSession({
      id: 'old',
      last_activity_at: 1_700_000_000_000,
      settled_at: 1_795_000_000_999,
    });
    const newest = makeSession({
      id: 'new',
      last_activity_at: 1_790_000_000_000,
      settled_at: 1_795_000_000_001,
    });
    const middle = makeSession({
      id: 'mid',
      last_activity_at: 1_750_000_000_000,
      settled_at: 1_795_000_000_500,
    });

    const sorted = selectSettledSessions([oldest, middle, newest]);
    expect(sorted.map((s) => s.id)).toEqual(['new', 'mid', 'old']);
  });
});

describe('projectMonogram and flat session selection', () => {
  it('produces compact two-character project badges and deterministic tones', () => {
    expect(projectMonogram('North-Star')).toBe('NO');
    expect(projectMonogram('eliv')).toBe('EL');
    expect(projectMonogram('x')).toBe('X');
    expect(projectTone('north-star')).toBe(projectTone('north-star'));
  });

  it('orders idle sessions chronologically and filters by project while leaving working/waiting/settled in drawers', () => {
    const idleNew = makeSession({ id: 'i2', project_id: 'p2', status: 'idle', last_activity_at: 300 });
    const idleOld = makeSession({ id: 'i1', project_id: 'p1', status: 'idle', last_activity_at: 200 });
    const working = makeSession({ id: 'w1', project_id: 'p1', status: 'working', last_activity_at: 350 });
    const waiting = makeSession({ id: 'wait', project_id: 'p1', status: 'waiting', last_activity_at: 400 });
    const settled = makeSession({ id: 'done', project_id: 'p1', status: 'settled', last_activity_at: 500 });
    expect(selectFlatSessions([idleOld, settled, waiting, working, idleNew], null).map((s) => s.id)).toEqual([
      'i2',
      'i1',
    ]);
    expect(selectFlatSessions([idleOld, settled, waiting, working, idleNew], 'p1').map((s) => s.id)).toEqual(['i1']);
  });

  it('filters sessions by title, project, branch, or profile and maps harness badges', () => {
    const s1 = makeSession({
      id: 'a',
      project_id: 'p1',
      title: 'Cache Eviction',
      git_branch: 'feat/cache-ttl',
      profile_name: 'claude',
    });
    const s2 = makeSession({
      id: 'b',
      project_id: 'p2',
      title: 'Desktop tray',
      git_branch: 'main',
      profile_name: 'pi',
    });
    const names = new Map([
      ['p1', 'North-Star'],
      ['p2', 'eliv'],
    ]);
    const nameFor = (id: string): string | undefined => names.get(id);
    expect(filterSessionsByQuery([s1, s2], nameFor, 'north').map((s) => s.id)).toEqual(['a']);
    expect(filterSessionsByQuery([s1, s2], nameFor, 'tray').map((s) => s.id)).toEqual(['b']);
    expect(filterSessionsByQuery([s1, s2], nameFor, 'feat/cache-ttl').map((s) => s.id)).toEqual(['a']);
  });
});

function makeProject(id: string): ProjectRecord {
  return {
    id,
    name: id,
    root_path: `/tmp/${id}`,
    default_profile: null,
    archived: false,
    created_at: 0,
    updated_at: 0,
    layout: null,
    base_branches: [],
    actions: [],
  };
}

describe('delegation helpers', () => {
  it('maps waiting delegated children to Waiting for you and surfaces them in waiting sessions', () => {
    const waitingChild = makeSession({
      id: 'child-1',
      kind: 'delegated',
      parent_session_id: 'parent-1',
      status: 'waiting',
      pty_alive: true,
      delegation: makeDelegation({ state: 'running' }),
    });
    expect(delegationStatePresentation(waitingChild)).toEqual({
      tone: 'warn',
      live: true,
      label: 'Waiting for you',
    });
    const failedChild = makeSession({
      id: 'child-fail',
      kind: 'delegated',
      parent_session_id: 'parent-1',
      status: 'error',
      delegation: makeDelegation({ state: 'failed' }),
    });
    const failedRoot = makeSession({ id: 'root-fail', status: 'error', last_activity_at: 500 });
    expect(selectWaitingSessions([waitingChild, failedChild, failedRoot]).map((s) => s.id)).toEqual([
      'child-1',
      'root-fail',
    ]);
  });
});

describe('delegation summary helpers', () => {
  it('summarizes child delegation states and sorts active delegations first', () => {
    const running = makeSession({
      id: 'd-run',
      kind: 'delegated',
      parent_session_id: 'p1',
      status: 'working',
      last_activity_at: 100,
      delegation: makeDelegation({ state: 'running' }),
    });
    const replied = makeSession({
      id: 'd-rep',
      kind: 'delegated',
      parent_session_id: 'p1',
      status: 'idle',
      last_activity_at: 500,
      delegation: makeDelegation({ state: 'replied' }),
    });
    const settled = makeSession({
      id: 'd-set',
      kind: 'delegated',
      parent_session_id: 'p1',
      status: 'settled',
      delegation: makeDelegation({ state: 'replied' }),
    });
    expect(summarizeChildCounts([running, replied])).toBe('1 running · 1 replied');
    expect(selectDelegatedSessions([replied, settled, running]).map((s) => s.id)).toEqual(['d-run', 'd-rep']);
  });
});

describe('groupIdleByProject', () => {
  it('orders grouped idle projects by newest idle activity first with empty projects last', () => {
    const groups = groupIdleByProject(
      [makeProject('alpha'), makeProject('beta'), makeProject('gamma')],
      [
        makeSession({ id: 's-beta', project_id: 'beta', status: 'idle', last_activity_at: 200 }),
        makeSession({ id: 's-gamma', project_id: 'gamma', status: 'idle', last_activity_at: 500 }),
      ],
    );
    expect(groups.map((g) => g.project.id)).toEqual(['gamma', 'beta', 'alpha']);
  });
});

describe('delegated children stay with their parent', () => {
  const parent = makeSession({ id: 'p1', status: 'idle' });
  const child = (id: string, state: DelegationSummary['state'], overrides: Partial<SessionView> = {}): SessionView =>
    makeSession({
      id,
      kind: 'delegated',
      parent_session_id: 'p1',
      status: 'idle',
      delegation: makeDelegation({ state }),
      ...overrides,
    });

  it('shows only in-flight or waiting children inline but counts every child', () => {
    const running = child('c-run', 'running', { status: 'working', last_activity_at: 100 });
    const waiting = child('c-wait', 'running', { status: 'waiting', last_activity_at: 50 });
    const replied = child('c-rep', 'replied', { last_activity_at: 900 });
    const settled = child('c-set', 'replied', { status: 'settled', last_activity_at: 800 });
    const cancelled = child('c-can', 'cancelled', { status: 'settled', last_activity_at: 700 });
    const all = [replied, settled, running, cancelled, waiting];

    expect(all.filter((c) => isActiveChild(c)).map((c) => c.id)).toEqual(['c-run', 'c-wait']);
    expect(orderChildren(all).map((c) => c.id)).toEqual(['c-run', 'c-wait', 'c-rep', 'c-set', 'c-can']);
    expect(summarizeChildCounts(all)).toBe('1 waiting · 1 running · 2 replied · 1 cancelled');
  });

  it('offers Settle only on top-level sessions and Reopen on children only to repair a mismatch', () => {
    expect(settleActionFor(parent, undefined)).toBe('settle');
    expect(settleActionFor(makeSession({ status: 'settled' }), undefined)).toBe('reopen');
    expect(settleActionFor(child('c1', 'replied'), parent)).toBeNull();
    expect(settleActionFor(child('c2', 'replied', { status: 'settled' }), parent)).toBe('reopen');
    const settledParent = makeSession({ id: 'p1', status: 'settled' });
    expect(settleActionFor(child('c3', 'replied', { status: 'settled' }), settledParent)).toBeNull();
  });
});

describe('sessionWorkLine', () => {
  it("reads a single repo's branch and totals as the repo's state", () => {
    expect(sessionWorkLine(makeSession({ git_insertions: 37, git_deletions: 14 }))).toEqual({
      label: 'master',
      extra: 0,
      insertions: 37,
      deletions: 14,
      source: 'repo',
    });
    expect(sessionWorkLine(makeSession({ git_branch: null }))).toBeNull();
  });

  it("prefers a wrapper session's own work, with how many other tasks it touched", () => {
    const work = { label: 'retry-backoff', extra: 1, files: 9, insertions: 54, deletions: 14, probed_at: 1 };
    expect(sessionWorkLine(makeSession({ git_branch: null, work }))).toEqual({
      label: 'retry-backoff',
      extra: 1,
      insertions: 54,
      deletions: 14,
      source: 'session',
    });
    expect(sessionWorkLabel(makeSession({ git_branch: null, work }))).toBe('retry-backoff');
    expect(sessionWorkLabel(makeSession({ git_branch: null }))).toBe('');
  });
});

function pr(number: number, state: 'open' | 'draft' | 'merged' | 'closed', own = true) {
  return {
    repo: 'cedar/cli',
    number,
    title: `PR ${String(number)}`,
    url: `https://github.com/cedar/cli/pull/${String(number)}`,
    state,
    checks: 'passing' as const,
    review: null,
    head_branch: 'dev/cache-ttl',
    updated_at: '2026-06-15T10:00:00Z',
    own,
  };
}

describe('pull requests on the card', () => {
  it('shows the first own pull request only while it is open or a draft', () => {
    expect(primaryPullRequest(makeSession({ prs: [pr(7, 'open'), pr(3, 'merged')] }))?.number).toBe(7);
    expect(primaryPullRequest(makeSession({ prs: [pr(8, 'draft')] }))?.number).toBe(8);
    expect(primaryPullRequest(makeSession({ prs: [pr(9, 'open', false), pr(7, 'open', true)] }))?.number).toBe(7);
    expect(primaryPullRequest(makeSession({ prs: [pr(9, 'open', false)] }))).toBeNull();
    expect(primaryPullRequest(makeSession({ prs: [pr(3, 'merged')] }))).toBeNull();
    expect(primaryPullRequest(makeSession({}))).toBeNull();
  });

  it('colours checks by outcome', () => {
    expect([prChecksTone('passing'), prChecksTone('failing'), prChecksTone('pending'), prChecksTone('none')]).toEqual([
      'ok',
      'fail',
      'warn',
      'neutral',
    ]);
  });
});

describe('browser terminal mounting', () => {
  it('moves a session to the front of the recent list once', () => {
    expect(touchRecent(['a', 'b', 'c'], 'c')).toEqual(['c', 'a', 'b']);
    expect(touchRecent([], 'a')).toEqual(['a']);
  });

  it('keeps the active terminal plus the most recent others, skipping dead sessions, in live order', () => {
    const live = ['s1', 's2', 's3', 's4', 's5'];
    // s9 is dead and must not take a slot; s5 is opened now.
    expect(selectMountedTerminals(live, ['s9', 's3', 's1', 's2'], 's5', 3)).toEqual(['s1', 's3', 's5']);
    // Nothing on screen (Overview): the recent ones stay mounted.
    expect(selectMountedTerminals(live, ['s2', 's4'], null, 3)).toEqual(['s2', 's4']);
    // Never opened in this tab: nothing mounted.
    expect(selectMountedTerminals(live, [], null, 8)).toEqual([]);
  });
});

function shiftEnter(
  type: string,
  extra: Readonly<Partial<{ ctrlKey: boolean; altKey: boolean; isComposing: boolean }>> = {},
) {
  return {
    type,
    key: 'Enter',
    shiftKey: true,
    ctrlKey: extra.ctrlKey ?? false,
    altKey: extra.altKey ?? false,
    metaKey: false,
    isComposing: extra.isComposing ?? false,
  };
}

describe('resolveTerminalKeyOverride', () => {
  it('maps Shift+Enter keydown to LF for interactive agent harnesses and suppresses follow-up events', () => {
    for (const harness of ['claude', 'codex', 'pi', 'agy'] as const) {
      expect(resolveTerminalKeyOverride(shiftEnter('keydown'), harness)).toEqual({ action: 'send', data: '\n' });
      expect(resolveTerminalKeyOverride(shiftEnter('keypress'), harness)).toEqual({ action: 'suppress' });
      expect(resolveTerminalKeyOverride(shiftEnter('keyup'), harness)).toEqual({ action: 'suppress' });
    }
  });

  it('passes through shells, plain Enter, modified combos, and IME composition', () => {
    expect(resolveTerminalKeyOverride(shiftEnter('keydown'), 'shell')).toEqual({ action: 'pass' });
    expect(resolveTerminalKeyOverride(shiftEnter('keydown', { ctrlKey: true }), 'claude')).toEqual({ action: 'pass' });
    expect(resolveTerminalKeyOverride(shiftEnter('keydown', { altKey: true }), 'pi')).toEqual({ action: 'pass' });
    expect(resolveTerminalKeyOverride(shiftEnter('keydown', { isComposing: true }), 'claude')).toEqual({
      action: 'pass',
    });
    expect(
      resolveTerminalKeyOverride(
        { type: 'keydown', key: 'Enter', shiftKey: false, ctrlKey: false, altKey: false, metaKey: false },
        'claude',
      ),
    ).toEqual({ action: 'pass' });
  });
});
