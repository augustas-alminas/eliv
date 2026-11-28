import { describe, expect, it } from 'vitest';
import {
  compactionLabel,
  evaluateExpiringSessions,
  filterByRailState,
  groupTurnBlocks,
  isCompacted,
  type HarnessCacheRules,
  type ProfilePublic,
  type SessionView,
  type TranscriptItem,
} from '$core';

const MIN = 60_000;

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
    pty_alive: false,
    delegation: null,
    ...overrides,
  };
}

const claude: ProfilePublic = {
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
};

describe('the Compacted rail filter', () => {
  const parked = makeSession({ id: 'parked', compacted_at: 5 });
  const settledParked = makeSession({ id: 'settled-parked', status: 'settled', compacted_at: 6 });
  const active = makeSession({ id: 'active' });

  it('keeps only sessions left at a compaction, settled ones included', () => {
    expect(isCompacted(parked)).toBe(true);
    expect(isCompacted(active)).toBe(false);
    expect(filterByRailState([parked, active, settledParked], 'compacted').map((s) => s.id)).toEqual([
      'parked',
      'settled-parked',
    ]);
  });

  it('passes every session through when no state filter is set', () => {
    const all = [parked, active];
    expect(filterByRailState(all, null)).toBe(all);
  });
});

describe('cache warnings for compacted sessions', () => {
  it('never warn: a compacted session was set aside on purpose', () => {
    const now = 100 * MIN;
    const ui: HarnessCacheRules = { claude: { warn_after_mins: 50, expire_after_mins: 60, notify: true } };
    const sessions = [
      makeSession({ id: 'expiring', last_activity_at: now - 56 * MIN }),
      makeSession({ id: 'parked', last_activity_at: now - 56 * MIN, compacted_at: now - 56 * MIN }),
    ];
    const expiring = evaluateExpiringSessions(sessions, new Map([['claude', claude]]), ui, new Map(), now);
    expect(expiring.map((item) => item.session.id)).toEqual(['expiring']);
  });
});

describe('compactions in the transcript', () => {
  it('labels a compaction with what the harness recorded', () => {
    expect(compactionLabel({ kind: 'compaction' })).toBe('Compacted');
    expect(
      compactionLabel({ kind: 'compaction', trigger: 'manual', tokens_before: 120_000, tokens_after: 12_000 }),
    ).toBe('Compacted · 120k → 12k tokens');
    expect(compactionLabel({ kind: 'compaction', trigger: 'auto', tokens_before: 90_000 })).toBe(
      'Compacted automatically · from 90k tokens',
    );
  });

  it('renders a compaction as its own segment and a harness command as the command line', () => {
    const boundary: TranscriptItem = {
      id: 'cl-1',
      role: 'system',
      timestamp: null,
      model: null,
      blocks: [{ kind: 'compaction', summary: 'What happened so far.', tokens_before: 2000, tokens_after: 900 }],
    };
    expect(groupTurnBlocks(boundary)).toEqual([
      { kind: 'compaction', key: 'cl-1-x-0', label: 'Compacted · 2k → 900 tokens', summary: 'What happened so far.' },
    ]);

    const command: TranscriptItem = {
      id: 'cl-2',
      role: 'user',
      timestamp: null,
      model: null,
      blocks: [{ kind: 'command', name: '/model', args: 'opus' }],
    };
    expect(groupTurnBlocks(command)).toEqual([{ kind: 'text', key: 'cl-2-c-0', text: '`/model opus`' }]);
  });
});
