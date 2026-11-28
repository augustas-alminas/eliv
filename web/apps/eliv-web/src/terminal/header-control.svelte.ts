/* oxlint-disable prefer-readonly-parameter-types -- manages inline session rename and toolbar actions */
import type { Toaster } from 'veil-ui';
import type { SessionView, WorkbenchStore } from '$core';

export class TerminalHeaderControl {
  editing = $state(false);
  draft = $state('');

  beginEdit(session: SessionView): void {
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

  async stop(store: WorkbenchStore, id: string, toaster: Toaster): Promise<void> {
    try {
      await store.killSession(id);
      toaster.show('PTY stopped');
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Stop failed');
    }
  }

  async resume(store: WorkbenchStore, id: string, toaster: Toaster): Promise<void> {
    try {
      await store.resumeSession(id);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Resume failed');
    }
  }

  async settle(store: WorkbenchStore, id: string, toaster: Toaster): Promise<void> {
    try {
      const result = await store.requestSettleSession(id);
      if (result === 'confirmed') toaster.show('Session settled');
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Settle failed');
    }
  }
}
