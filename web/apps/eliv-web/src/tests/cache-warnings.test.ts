import { describe, expect, it } from 'vitest';
import {
  evaluateExpiringSessions,
  formatCacheRemaining,
  resolveCacheWarningRule,
  type HarnessCacheRules,
  type ProfilePublic,
  type SessionView,
} from '$core';

const MIN = 60_000;

function makeProfile(overrides: Partial<ProfilePublic> = {}): ProfilePublic {
  return {
    name: 'claude',
    harness: 'claude',
    label: 'Claude',
    binary: 'claude',
    available: true,
    hook_mode: 'ephemeral_cli',
    supports_import: true,
    supports_delegation: true,
    allow_delegation: false,
    model: null,
    effort: null,
    ...overrides,
  };
}

function makeSession(overrides: Partial<SessionView> = {}): SessionView {
  return {
    id: 's1',
    project_id: 'p1',
    profile_name: 'claude',
    harness: 'claude',
    kind: 'interactive',
    parent_session_id: null,
    title: 'Fix bug',
    title_source: 'user',
    status: 'idle',
    cwd: 'C:/workspace/app',
    git_branch: null,
    git_dirty_files: null,
    git_insertions: null,
    git_deletions: null,
    native_session_id: null,
    transcript_path: null,
    exit_code: null,
    error_message: null,
    created_at: 0,
    updated_at: 0,
    last_activity_at: 0,
    settled_at: null,
    pty_alive: true,
    delegation: null,
    ...overrides,
  };
}

describe('resolveCacheWarningRule', () => {
  it('prefers per-profile override over harness default and ignores disabled or invalid windows', () => {
    const ui: HarnessCacheRules = { claude: { warn_after_mins: 50, expire_after_mins: 60, notify: true } };
    expect(resolveCacheWarningRule(makeProfile(), ui)?.warn_after_mins).toBe(50);

    const lockedOff = makeProfile({ cache_warning: { warn_after_mins: 0, expire_after_mins: 60, notify: false } });
    expect(resolveCacheWarningRule(lockedOff, ui)).toBeNull();

    const custom = makeProfile({ cache_warning: { warn_after_mins: 4, expire_after_mins: 5, notify: false } });
    expect(resolveCacheWarningRule(custom, ui)).toEqual({ warn_after_mins: 4, expire_after_mins: 5, notify: false });
  });
});

describe('evaluateExpiringSessions', () => {
  it('promotes unsettled idle root sessions inside [warn, expire), soonest first, honoring dismissals', () => {
    const now = 100 * MIN;
    const profiles = new Map([['claude', makeProfile()]]);
    const ui: HarnessCacheRules = { claude: { warn_after_mins: 50, expire_after_mins: 60, notify: true } };
    const sessions = [
      makeSession({ id: 'fresh', last_activity_at: now - 30 * MIN }),
      makeSession({ id: 'soon', last_activity_at: now - 56 * MIN }),
      makeSession({ id: 'later', last_activity_at: now - 51 * MIN }),
      makeSession({ id: 'expired', last_activity_at: now - 62 * MIN }),
      makeSession({ id: 'working', status: 'working', last_activity_at: now - 55 * MIN }),
      makeSession({ id: 'stopped', pty_alive: false, last_activity_at: now - 53 * MIN }),
      makeSession({ id: 'settled', status: 'settled', pty_alive: false, last_activity_at: now - 55 * MIN }),
      makeSession({ id: 'child', parent_session_id: 'soon', last_activity_at: now - 55 * MIN }),
      makeSession({ id: 'dismissed', last_activity_at: now - 54 * MIN }),
      makeSession({
        id: 'server-dismissed',
        last_activity_at: now - 52 * MIN,
        cache_warning_dismissed_at: now - 52 * MIN,
      }),
    ];
    const dismissed = new Map([['dismissed', now - 54 * MIN]]);
    const result = evaluateExpiringSessions(sessions, profiles, ui, dismissed, now);
    expect(result.map((r) => [r.session.id, r.remainingMins])).toEqual([
      ['soon', 4],
      ['stopped', 7],
      ['later', 9],
    ]);
    expect(formatCacheRemaining(result[0]?.remainingMs ?? 0)).toBe('~4m left');
    expect(formatCacheRemaining(30_000)).toBe('<1m left');
  });
});
