/* oxlint-disable prefer-readonly-parameter-types -- manages inline session rename and header settle confirmation */
import type { Toaster } from 'veil-ui';
import { isRunningSession, runSessionReopen, runSessionSettle, type SessionView, type WorkbenchStore } from '$core';

const ARM_TIMEOUT_MS = 3500;

export class TerminalHeaderControl {
  editing = $state(false);
  draft = $state('');
  armedSettleSessionId = $state<string | null>(null);
  #armTimer: ReturnType<typeof setTimeout> | undefined;

  beginEdit(session: SessionView): void {
    this.disarm();
    this.draft = session.title;
    this.editing = true;
  }

  cancel(): void {
    this.editing = false;
  }

  async commit(store: WorkbenchStore, session: SessionView, toaster: Toaster): Promise<void> {
    this.editing = false;
    const next = this.draft.trim();
    if (next === '' || next === session.title) return;
    try {
      await store.renameSession(session.id, next);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Rename failed');
    }
  }

  isSettleArmed(sessionId: string): boolean {
    return this.armedSettleSessionId === sessionId;
  }

  /**
   * Settles the session from the header bar. While a session is actively running or awaiting input,
   * the first click arms inline confirmation so a stray click never terminates live work.
   */
  requestSettle(store: WorkbenchStore, session: SessionView, toaster: Toaster): void {
    if (isRunningSession(session) && this.armedSettleSessionId !== session.id) {
      this.#arm(session.id);
      return;
    }
    this.disarm();
    runSessionSettle(store, session, toaster);
  }

  reopen(store: WorkbenchStore, sessionId: string, toaster: Toaster): void {
    this.disarm();
    runSessionReopen(store, sessionId, toaster);
  }

  disarm(): void {
    if (this.#armTimer !== undefined) {
      clearTimeout(this.#armTimer);
      this.#armTimer = undefined;
    }
    this.armedSettleSessionId = null;
  }

  dispose(): void {
    this.disarm();
  }

  #arm(sessionId: string): void {
    this.disarm();
    this.armedSettleSessionId = sessionId;
    this.#armTimer = setTimeout(() => {
      this.#armTimer = undefined;
      this.armedSettleSessionId = null;
    }, ARM_TIMEOUT_MS);
  }
}
