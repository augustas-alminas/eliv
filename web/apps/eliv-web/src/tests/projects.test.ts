import { describe, expect, it } from 'vitest';
import {
  buildProfileBadges,
  firstStaleProjectId,
  moveItem,
  prReviewBadge,
  projectsByRecentActivity,
  projectSessionCounts,
  selectSessionsWithOpenPrs,
  sessionCountLabel,
  splitDisplayPath,
  upsertProfile,
  type ProfilePublic,
  type ProjectProviderStatus,
  type ProjectRecord,
  type PullRequest,
  type SessionView,
} from '$core';

function makeSession(id: string, projectId: string, live: boolean, lastActivity = 1000): SessionView {
  return {
    id,
    project_id: projectId,
    profile_name: 'claude',
    harness: 'claude',
    kind: 'interactive',
    parent_session_id: null,
    title: id,
    title_source: 'auto',
    status: 'idle',
    cwd: '/tmp',
    git_branch: null,
    git_dirty_files: null,
    git_insertions: null,
    git_deletions: null,
    native_session_id: null,
    transcript_path: null,
    exit_code: null,
    error_message: null,
    created_at: 1000,
    updated_at: 1000,
    last_activity_at: lastActivity,
    settled_at: null,
    pty_alive: live,
    delegation: null,
  };
}

function hook(stale: boolean): ProjectProviderStatus {
  return {
    harness: 'agy',
    mode: 'project_local',
    ready: !stale,
    installed: true,
    stale,
    path: null,
    git_tracked: false,
    detail: '',
  };
}

describe('projectSessionCounts', () => {
  it('counts sessions and live terminals per project', () => {
    const counts = projectSessionCounts([
      makeSession('a', 'p1', true, 3000),
      makeSession('b', 'p1', false, 5000),
      makeSession('c', 'p2', false, 4000),
    ]);
    expect(counts.get('p1')).toEqual({ total: 2, live: 1, lastActivity: 5000 });
    expect(counts.get('p2')).toEqual({ total: 1, live: 0, lastActivity: 4000 });
    expect(counts.get('p3')).toBeUndefined();
    expect(sessionCountLabel(counts.get('p1'))).toBe('1 live · 2 sessions');
    expect(sessionCountLabel(counts.get('p2'))).toBe('1 session');
    expect(sessionCountLabel(counts.get('p3'))).toBe('No sessions');
  });
});

describe('firstStaleProjectId', () => {
  it('finds the first project whose hook needs a sync', () => {
    expect(firstStaleProjectId({ p1: [hook(false)], p2: [hook(true)] })).toBe('p2');
    expect(firstStaleProjectId({ p1: [hook(false)] })).toBeNull();
    expect(firstStaleProjectId({})).toBeNull();
  });
});

describe('moveItem', () => {
  it('moves one item up or down and leaves the ends alone', () => {
    const list = ['a', 'b', 'c'];
    expect(moveItem(list, 2, -1)).toEqual(['a', 'c', 'b']);
    expect(moveItem(list, 0, 1)).toEqual(['b', 'a', 'c']);
    expect(moveItem(list, 0, -1)).toBe(list);
    expect(moveItem(list, 2, 1)).toBe(list);
    expect(moveItem(list, 5, -1)).toBe(list);
  });
});

function project(id: string): ProjectRecord {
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

describe('projectsByRecentActivity', () => {
  it('puts the most recently used projects first and keeps unused ones in order after them', () => {
    const counts = projectSessionCounts([makeSession('a', 'p2', false, 2000), makeSession('b', 'p3', false, 9000)]);
    const order = projectsByRecentActivity([project('p1'), project('p2'), project('p3'), project('p4')], counts);
    expect(order.map((p) => p.id)).toEqual(['p3', 'p2', 'p1', 'p4']);
  });
});

function knownPr(number: number, overrides: Partial<PullRequest> = {}): PullRequest {
  return {
    repo: 'cedar/core',
    number,
    title: `PR ${String(number)}`,
    url: `https://github.com/cedar/core/pull/${String(number)}`,
    state: 'open',
    checks: 'failing',
    review: null,
    head_branch: 'feat/metrics',
    updated_at: `2026-06-15T10:${String(number).padStart(2, '0')}:00Z`,
    own: true,
    ...overrides,
  };
}

describe('selectSessionsWithOpenPrs', () => {
  it('claims each own open PR for its most recently active root session, keeping settled sessions and grouping multi-PR sessions', () => {
    const older = { ...makeSession('old', 'p1', false, 1000), prs: [knownPr(7)] };
    const child = {
      ...makeSession('child', 'p1', true, 9000),
      parent_session_id: 'new',
      prs: [knownPr(7)],
    };
    const newerSettled = {
      ...makeSession('new', 'p1', false, 5000),
      status: 'settled' as const,
      prs: [knownPr(7), knownPr(9, { repo: 'cedar/web', state: 'draft' })],
    };
    const onlyOtherAndMerged = {
      ...makeSession('other', 'p1', true, 8000),
      prs: [knownPr(11, { own: false }), knownPr(12, { state: 'merged' })],
    };

    const rows = selectSessionsWithOpenPrs([older, child, newerSettled, onlyOtherAndMerged]);
    expect(rows.map((r) => r.session.id)).toEqual(['new']);
    expect(rows[0]?.prs.map((p) => p.number)).toEqual([9, 7]);
  });

  it('shows actionable review and draft badges without tautological Open or Review required labels', () => {
    expect(prReviewBadge(knownPr(1, { review: 'changes_requested', state: 'draft' }))).toEqual({
      label: 'Changes requested',
      tone: 'warn',
    });
    expect(prReviewBadge(knownPr(2, { state: 'draft' }))).toEqual({ label: 'Draft', tone: 'neutral' });
    expect(prReviewBadge(knownPr(3, { review: 'approved' }))).toEqual({ label: 'Approved', tone: 'ok' });
    expect(prReviewBadge(knownPr(4, { review: 'review_required' }))).toBeNull();
    expect(prReviewBadge(knownPr(5))).toBeNull();
  });
});

describe('splitDisplayPath', () => {
  it('keeps the trailing segment and its separator intact for Windows, POSIX and relative paths', () => {
    expect(splitDisplayPath('C:\\Users\\alice\\dev\\eliv')).toEqual({
      head: 'C:\\Users\\alice\\dev',
      tail: '\\eliv',
    });
    expect(splitDisplayPath('/home/alice/eliv/config.toml')).toEqual({
      head: '/home/alice/eliv',
      tail: '/config.toml',
    });
    expect(splitDisplayPath('export-csv/api')).toEqual({ head: 'export-csv', tail: '/api' });
    expect(splitDisplayPath('C:\\')).toEqual({ head: '', tail: 'C:\\' });
    expect(splitDisplayPath('notes')).toEqual({ head: '', tail: 'notes' });
  });
});

function makeProfile(
  name: string,
  harness: ProfilePublic['harness'],
  label = name,
  overrides: Partial<ProfilePublic> = {},
): ProfilePublic {
  return {
    name,
    harness,
    label,
    binary: harness,
    available: true,
    hook_mode: 'ephemeral_cli',
    supports_import: true,
    supports_delegation: false,
    allow_delegation: false,
    model: null,
    effort: null,
    ...overrides,
  };
}

describe('buildProfileBadges', () => {
  it('omits badges for single-profile harnesses unless explicitly set, and falls back when sharing a harness', () => {
    const single = buildProfileBadges([makeProfile('claude', 'claude', 'Claude'), makeProfile('pi', 'pi', 'Pi')]);
    expect(single.size).toBe(0);

    const singleExplicit = buildProfileBadges([
      makeProfile('claude-alt', 'claude', 'Claude Alt', { badge: 'b' }),
      makeProfile('pi', 'pi', 'Pi'),
    ]);
    expect(singleExplicit.get('claude-alt')).toBe('B');
    expect(singleExplicit.has('pi')).toBe(false);

    const defaultPlusAlt = buildProfileBadges([
      makeProfile('claude', 'claude', 'Claude'),
      makeProfile('claude-alt', 'claude', 'Claude Alt'),
      makeProfile('pi', 'pi', 'Pi'),
    ]);
    expect(defaultPlusAlt.has('claude')).toBe(false);
    expect(defaultPlusAlt.get('claude-alt')).toBe('A');
    expect(defaultPlusAlt.has('pi')).toBe(false);

    const explicitPlusAuto = buildProfileBadges([
      makeProfile('claude-primary', 'claude', 'Primary', { badge: 'P' }),
      makeProfile('claude-beta', 'claude', 'Beta'),
      makeProfile('claude-build', 'claude', 'Build'),
    ]);
    expect(explicitPlusAuto.get('claude-primary')).toBe('P');
    expect(explicitPlusAuto.get('claude-beta')).toBe('1');
    expect(explicitPlusAuto.get('claude-build')).toBe('2');

    const numbered = buildProfileBadges([
      makeProfile('claude-a', 'claude', 'Account 1'),
      makeProfile('claude-b', 'claude', 'Account 2'),
    ]);
    expect(numbered.get('claude-a')).toBe('1');
    expect(numbered.get('claude-b')).toBe('2');
  });
});

describe('upsertProfile', () => {
  it('replaces existing profiles by name and keeps them sorted alphabetically', () => {
    const first = upsertProfile([], makeProfile('pi', 'pi', 'Pi'));
    const second = upsertProfile(first, makeProfile('claude', 'claude', 'Claude'));
    expect(second.map((p) => p.name)).toEqual(['claude', 'pi']);
    const updated = upsertProfile(second, makeProfile('pi', 'pi', 'Pi Fast', { badge: 'F' }));
    expect(updated.find((p) => p.name === 'pi')?.badge).toBe('F');
    expect(updated.length).toBe(2);
  });
});
