import { describe, expect, it } from 'vitest';
import { isPaletteChord, PALETTE_SETTLED_LIMIT, sessionJumpEntries, type SessionView } from '$core';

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
    status: 'idle',
    cwd: '/tmp/p1',
    git_branch: 'main',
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
    settled_at: null,
    pty_alive: false,
    delegation: null,
    ...overrides,
  };
}

const names = new Map([['p1', 'eliv']]);
const projectName = (id: string): string | undefined => names.get(id);

describe('sessionJumpEntries', () => {
  it('lists open sessions by latest activity, then settled ones, leaving out the session on screen', () => {
    const sessions = [
      makeSession({ id: 'old', last_activity_at: 1 }),
      makeSession({ id: 'settled', status: 'settled', last_activity_at: 9 }),
      makeSession({ id: 'current', last_activity_at: 8 }),
      makeSession({ id: 'new', last_activity_at: 5, status: 'working' }),
    ];
    const entries = sessionJumpEntries(sessions, projectName, 'current');
    expect(entries.map((e) => [e.sessionId, e.group])).toEqual([
      ['new', 'Sessions'],
      ['old', 'Sessions'],
      ['settled', 'Settled'],
    ]);
  });

  it('labels each session with its project and matches on project, profile, harness and branch', () => {
    const [entry] = sessionJumpEntries(
      [makeSession({ title: 'Fix rail', git_branch: 'feat/rail', harness: 'pi', profile_name: 'pi' })],
      projectName,
      null,
    );
    expect(entry?.label).toBe('Fix rail · eliv');
    expect(entry?.words).toEqual(['eliv', 'pi', 'pi', 'feat/rail']);
  });

  it('falls back to the project id and skips a missing branch', () => {
    const [entry] = sessionJumpEntries([makeSession({ project_id: 'gone', git_branch: null })], projectName, null);
    expect(entry?.label).toBe('Session · gone');
    expect(entry?.words).toEqual(['gone', 'claude', 'claude']);
  });

  it('keeps only the most recent settled sessions', () => {
    const settled = Array.from({ length: PALETTE_SETTLED_LIMIT + 5 }, (_, i) =>
      makeSession({ id: `s${String(i)}`, status: 'settled', last_activity_at: i }),
    );
    const entries = sessionJumpEntries(settled, projectName, null);
    expect(entries).toHaveLength(PALETTE_SETTLED_LIMIT);
    expect(entries[0]?.sessionId).toBe(`s${String(PALETTE_SETTLED_LIMIT + 4)}`);
  });
});

type ChordEvent = Parameters<typeof isPaletteChord>[0];

function key(overrides: Partial<ChordEvent>): ChordEvent {
  return { key: 'P', code: 'KeyP', ctrlKey: true, metaKey: false, altKey: false, shiftKey: true, ...overrides };
}

describe('isPaletteChord', () => {
  it('opens on Ctrl+Shift+P and Cmd+Shift+P', () => {
    expect(isPaletteChord(key({}))).toBe(true);
    expect(isPaletteChord(key({ ctrlKey: false, metaKey: true }))).toBe(true);
  });

  it('leaves plain Ctrl+P, Alt chords and held-down repeats alone', () => {
    expect(isPaletteChord(key({ shiftKey: false }))).toBe(false);
    expect(isPaletteChord(key({ altKey: true }))).toBe(false);
    expect(isPaletteChord(key({ repeat: true }))).toBe(false);
    expect(isPaletteChord(key({ key: 'O', code: 'KeyO' }))).toBe(false);
  });
});
