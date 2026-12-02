import { describe, expect, it, vi } from 'vitest';
import type { ToastAction } from 'veil-ui';
import {
  buildSessionOverflowEntries,
  runSessionSettle,
  type SessionActionStore,
  type SessionActionToaster,
  type SessionView,
} from '$core';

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

function makeFakeToaster(): {
  readonly toaster: SessionActionToaster;
  readonly calls: Array<{ readonly message: string; readonly action?: ToastAction }>;
} {
  const calls: Array<{ readonly message: string; readonly action?: ToastAction }> = [];
  const toaster: SessionActionToaster = {
    show(message: string, action?: ToastAction) {
      calls.push(action === undefined ? { message } : { message, action });
      return calls.length;
    },
  };
  return { toaster, calls };
}

function makeFakeStore(settleResult: 'confirmed' | 'prompted' = 'confirmed'): {
  readonly store: SessionActionStore;
  readonly settleSession: ReturnType<typeof vi.fn>;
  readonly requestSettleSession: ReturnType<typeof vi.fn>;
  readonly requestDeleteSession: ReturnType<typeof vi.fn>;
} {
  const settleSession = vi
    .fn<(id: string, settled: boolean) => Promise<SessionView>>()
    .mockResolvedValue(makeSession({ status: 'idle', pty_alive: false }));
  const requestSettleSession = vi
    .fn<(id: string) => Promise<'confirmed' | 'prompted'>>()
    .mockResolvedValue(settleResult);
  const requestDeleteSession = vi.fn<(id: string) => void>();
  const store: SessionActionStore = {
    sessionById: new Map<string, SessionView>(),
    settleSession,
    requestSettleSession,
    requestDeleteSession,
    killSession: vi.fn<(id: string) => Promise<SessionView>>().mockResolvedValue(makeSession({ pty_alive: false })),
    resumeSession: vi.fn<(id: string) => Promise<SessionView>>().mockResolvedValue(makeSession({ pty_alive: true })),
    cancelDelegation: vi.fn<(id: string) => Promise<void>>().mockResolvedValue(),
  };
  return { store, settleSession, requestSettleSession, requestDeleteSession };
}

describe('runSessionSettle', () => {
  it('offers an Undo toast action when settling an already-stopped session', async () => {
    const { store, settleSession } = makeFakeStore('confirmed');
    const { toaster, calls } = makeFakeToaster();

    runSessionSettle(store, makeSession({ id: 's-stop', pty_alive: false }), toaster);
    await vi.waitFor(() => {
      expect(calls).toHaveLength(1);
    });

    expect(calls[0]?.message).toBe('Session settled');
    expect(calls[0]?.action?.label).toBe('Undo');

    calls[0]?.action?.act();
    await vi.waitFor(() => {
      expect(settleSession).toHaveBeenCalledWith('s-stop', false);
    });
  });

  it('omits Undo when settling a live session whose PTY was terminated', async () => {
    const { store } = makeFakeStore('confirmed');
    const { toaster, calls } = makeFakeToaster();

    runSessionSettle(store, makeSession({ id: 's-live', pty_alive: true }), toaster);
    await vi.waitFor(() => {
      expect(calls).toHaveLength(1);
    });

    expect(calls[0]).toEqual({ message: 'Session settled' });
  });

  it('stays quiet when settling opens a confirmation dialog', async () => {
    const { store, requestSettleSession } = makeFakeStore('prompted');
    const { toaster, calls } = makeFakeToaster();

    runSessionSettle(store, makeSession({ id: 's-parent', pty_alive: false }), toaster);
    await vi.waitFor(() => {
      expect(requestSettleSession).toHaveBeenCalledWith('s-parent');
    });
    await Promise.resolve();

    expect(calls).toHaveLength(0);
  });
});

describe('buildSessionOverflowEntries', () => {
  it('orders Stop/Resume, Rename, Settle/Reopen, separator, and danger Delete', () => {
    const { store } = makeFakeStore();
    const { toaster } = makeFakeToaster();

    const liveLabels = buildSessionOverflowEntries(store, makeSession({ pty_alive: true }), toaster, () => {}).map(
      (entry) => (entry === 'separator' ? '---' : entry.label),
    );
    expect(liveLabels).toEqual(['Stop terminal', 'Rename', 'Settle', '---', 'Delete session…']);

    const settledLabels = buildSessionOverflowEntries(
      store,
      makeSession({ pty_alive: false, status: 'settled' }),
      toaster,
      () => {},
    ).map((entry) => (entry === 'separator' ? '---' : entry.label));
    expect(settledLabels).toEqual(['Resume in terminal', 'Rename', 'Reopen', '---', 'Delete session…']);
  });
});
