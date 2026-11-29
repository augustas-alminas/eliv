import { describe, expect, it } from 'vitest';
import { nextUnreadOnUpsert, reconcileUnreadIds, type SessionView } from '$core';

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
    created_at: 100,
    updated_at: 200,
    last_activity_at: 200,
    settled_at: null,
    pty_alive: true,
    delegation: null,
    ...overrides,
  };
}

describe('nextUnreadOnUpsert', () => {
  it('marks an unfocused root session when transitioning from working to idle', () => {
    const updated = nextUnreadOnUpsert(
      new Set(),
      makeSession({ status: 'working' }),
      makeSession({ status: 'idle' }),
      false,
    );
    expect(updated.has('s1')).toBe(true);
  });

  it('ignores viewed, delegated, dead-PTY, or already-idle sessions', () => {
    const working = makeSession({ status: 'working' });
    const idle = makeSession({ status: 'idle' });
    const childWork = makeSession({ status: 'working', parent_session_id: 'parent' });
    const childIdle = makeSession({ status: 'idle', parent_session_id: 'parent' });
    const deadIdle = makeSession({ status: 'idle', pty_alive: false });
    expect(nextUnreadOnUpsert(new Set(), working, idle, true).size).toBe(0);
    expect(nextUnreadOnUpsert(new Set(), idle, idle, false).size).toBe(0);
    expect(nextUnreadOnUpsert(new Set(), undefined, idle, false).size).toBe(0);
    expect(nextUnreadOnUpsert(new Set(), childWork, childIdle, false).size).toBe(0);
    expect(nextUnreadOnUpsert(new Set(), working, deadIdle, false).size).toBe(0);
  });

  it('clears an unread session when it resumes working, settles, or is viewed', () => {
    const initial = new Set(['s1']);
    const idle = makeSession({ status: 'idle' });
    expect(nextUnreadOnUpsert(initial, idle, makeSession({ status: 'working' }), false).size).toBe(0);
    expect(nextUnreadOnUpsert(initial, idle, makeSession({ status: 'settled' }), false).size).toBe(0);
    expect(nextUnreadOnUpsert(initial, idle, idle, true).size).toBe(0);
  });
});

describe('reconcileUnreadIds', () => {
  it('prunes stale IDs and adopts server-owned unread_done flags on bootstrap', () => {
    const stored = new Set(['s-keep', 's-working', 's-dead', 's-gone']);
    const sessions = [
      makeSession({ id: 's-keep', status: 'idle', pty_alive: true }),
      makeSession({ id: 's-server-done', status: 'idle', pty_alive: true, unread_done: true }),
      makeSession({ id: 's-other-idle', status: 'idle', pty_alive: true, unread_done: false }),
      makeSession({ id: 's-working', status: 'working', pty_alive: true, unread_done: true }),
      makeSession({ id: 's-dead', status: 'idle', pty_alive: false, unread_done: true }),
    ];
    expect([...reconcileUnreadIds(stored, sessions)]).toEqual(['s-keep', 's-server-done']);
  });
});
