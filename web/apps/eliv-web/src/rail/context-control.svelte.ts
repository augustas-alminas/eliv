/* oxlint-disable prefer-readonly-parameter-types -- manages rail context menu via veil-ui ContextMenuControl */
import { ContextMenuControl, type Toaster } from 'veil-ui';
import type { SessionView, WorkbenchStore } from '$core';
import { sessionMenuEntries } from './rail-menu';

const ANCHOR_GAP = 4;

export class RailContextControl {
  readonly menu = new ContextMenuControl();
  #sessionId = $state<string | null>(null);
  #anchor: HTMLElement | null = null;

  get active(): { readonly sessionId: string } | null {
    return this.menu.open && this.#sessionId !== null ? { sessionId: this.#sessionId } : null;
  }

  open(
    event: MouseEvent,
    store: WorkbenchStore,
    session: SessionView,
    toaster: Toaster,
    beginRename: () => void,
  ): void {
    this.#sessionId = session.id;
    this.#anchor = null;
    this.menu.openEvent(event, sessionMenuEntries(store, session, toaster, beginRename), 'Session actions');
  }

  openAt(
    anchor: HTMLElement,
    store: WorkbenchStore,
    session: SessionView,
    toaster: Toaster,
    beginRename: () => void,
  ): void {
    if (this.menu.open && this.#sessionId === session.id && this.#anchor === anchor) {
      this.close();
      return;
    }
    this.#sessionId = session.id;
    this.#anchor = anchor;
    const rect = anchor.getBoundingClientRect();
    this.menu.openAt(
      rect.left,
      rect.bottom + ANCHOR_GAP,
      sessionMenuEntries(store, session, toaster, beginRename),
      'Session actions',
    );
  }

  close(): void {
    this.#sessionId = null;
    this.#anchor = null;
    this.menu.close();
  }
}
