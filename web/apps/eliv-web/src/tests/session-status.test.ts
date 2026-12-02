import { describe, expect, it } from 'vitest';
import {
  isDefaultReadySession,
  isStoppedIdleSession,
  sessionStatusBadge,
  type DelegationSummary,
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

function makeSession(overrides: Partial<SessionView> = {}): SessionView {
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
    pty_alive: true,
    delegation: null,
    ...overrides,
  };
}

describe('isDefaultReadySession and isStoppedIdleSession', () => {
  it('distinguishes default live Ready from stopped idle and delegated sessions', () => {
    expect(isDefaultReadySession(makeSession({ status: 'idle', pty_alive: true }))).toBe(true);
    expect(isDefaultReadySession(makeSession({ status: 'idle', pty_alive: false }))).toBe(false);
    expect(isDefaultReadySession(makeSession({ status: 'working', pty_alive: true }))).toBe(false);
    expect(
      isDefaultReadySession(
        makeSession({
          kind: 'delegated',
          status: 'idle',
          pty_alive: true,
          delegation: makeDelegation({ state: 'replied' }),
        }),
      ),
    ).toBe(false);

    expect(isStoppedIdleSession(makeSession({ status: 'idle', pty_alive: false }))).toBe(true);
    expect(isStoppedIdleSession(makeSession({ status: 'idle', pty_alive: true }))).toBe(false);
    expect(isStoppedIdleSession(makeSession({ status: 'error', pty_alive: false }))).toBe(false);
    expect(isStoppedIdleSession(makeSession({ status: 'settled', pty_alive: false }))).toBe(false);
  });
});

describe('sessionStatusBadge (interactive)', () => {
  it('classifies interactive session states for header and hover surfaces', () => {
    expect(sessionStatusBadge(makeSession({ status: 'idle', pty_alive: true }))).toEqual({
      kind: 'ready',
      tone: 'ok',
      label: 'Ready',
    });
    expect(sessionStatusBadge(makeSession({ status: 'idle', pty_alive: false }))).toEqual({
      kind: 'muted',
      tone: 'neutral',
      label: 'Stopped',
    });
    expect(sessionStatusBadge(makeSession({ status: 'working', pty_alive: true }))).toEqual({
      kind: 'spinner',
      tone: 'info',
      label: 'Working',
    });
    expect(sessionStatusBadge(makeSession({ status: 'starting', pty_alive: true }))).toEqual({
      kind: 'spinner',
      tone: 'info',
      label: 'Starting',
    });
    expect(sessionStatusBadge(makeSession({ status: 'waiting', pty_alive: true }))).toEqual({
      kind: 'warn',
      tone: 'warn',
      label: 'Waiting',
    });
    expect(sessionStatusBadge(makeSession({ status: 'error', pty_alive: false }))).toEqual({
      kind: 'fail',
      tone: 'fail',
      label: 'Error',
    });
    expect(sessionStatusBadge(makeSession({ status: 'settled', pty_alive: false }))).toEqual({
      kind: 'muted',
      tone: 'neutral',
      label: 'Settled',
    });
  });
});

describe('sessionStatusBadge (delegated)', () => {
  it('classifies active and attention delegated states', () => {
    const run = makeSession({ kind: 'delegated', status: 'working', delegation: makeDelegation({ state: 'running' }) });
    const queued = makeSession({ kind: 'delegated', status: 'idle', delegation: makeDelegation({ state: 'queued' }) });
    const wait = makeSession({
      kind: 'delegated',
      status: 'waiting',
      delegation: makeDelegation({ state: 'running' }),
    });
    expect(sessionStatusBadge(run)).toEqual({ kind: 'spinner', tone: 'info', label: 'Running' });
    expect(sessionStatusBadge(queued)).toEqual({ kind: 'spinner', tone: 'neutral', label: 'Queued' });
    expect(sessionStatusBadge(wait)).toEqual({ kind: 'warn', tone: 'warn', label: 'Waiting for you' });
  });

  it('classifies terminal delegated states', () => {
    const replied = makeSession({
      kind: 'delegated',
      status: 'idle',
      delegation: makeDelegation({ state: 'replied' }),
    });
    const failed = makeSession({
      kind: 'delegated',
      status: 'idle',
      pty_alive: false,
      delegation: makeDelegation({ state: 'failed' }),
    });
    const cancelled = makeSession({
      kind: 'delegated',
      status: 'idle',
      pty_alive: false,
      delegation: makeDelegation({ state: 'cancelled' }),
    });
    expect(sessionStatusBadge(replied)).toEqual({ kind: 'ok', tone: 'ok', label: 'Replied' });
    expect(sessionStatusBadge(failed)).toEqual({ kind: 'fail', tone: 'fail', label: 'Failed' });
    expect(sessionStatusBadge(cancelled)).toEqual({ kind: 'muted', tone: 'neutral', label: 'Cancelled' });
  });
});
