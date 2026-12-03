/* oxlint-disable prefer-readonly-parameter-types -- manages rail context menu coordinates and closing */
import type { MenuEntry, Toaster } from 'veil-ui';
import type { SessionView, WorkbenchStore } from '$core';
import { sessionMenuEntries } from './rail-menu';

const MENU_ESTIMATED_W = 220;
const MENU_ESTIMATED_H = 240;
const MENU_MARGIN = 8;
const ANCHOR_GAP = 4;

export interface RailContextState {
  readonly sessionId: string;
  readonly anchor: HTMLElement | null;
  readonly x: number;
  readonly y: number;
  readonly entries: readonly MenuEntry[];
}

function clampPosition(rawX: number, rawY: number): { readonly x: number; readonly y: number } {
  const maxX = Math.max(MENU_MARGIN, globalThis.innerWidth - MENU_ESTIMATED_W);
  const maxY = Math.max(MENU_MARGIN, globalThis.innerHeight - MENU_ESTIMATED_H);
  return {
    x: Math.max(MENU_MARGIN, Math.min(rawX, maxX)),
    y: Math.max(MENU_MARGIN, Math.min(rawY, maxY)),
  };
}

export class RailContextControl {
  active = $state<RailContextState | null>(null);

  open(
    event: MouseEvent,
    store: WorkbenchStore,
    session: SessionView,
    toaster: Toaster,
    beginRename: () => void,
  ): void {
    event.preventDefault();
    const { x, y } = clampPosition(event.clientX, event.clientY);
    this.active = {
      sessionId: session.id,
      anchor: null,
      x,
      y,
      entries: sessionMenuEntries(store, session, toaster, beginRename),
    };
  }

  openAt(
    anchor: HTMLElement,
    store: WorkbenchStore,
    session: SessionView,
    toaster: Toaster,
    beginRename: () => void,
  ): void {
    if (this.active?.sessionId === session.id && this.active.anchor === anchor) {
      this.close();
      return;
    }
    const rect = anchor.getBoundingClientRect();
    const { x, y } = clampPosition(rect.left, rect.bottom + ANCHOR_GAP);
    this.active = {
      sessionId: session.id,
      anchor,
      x,
      y,
      entries: sessionMenuEntries(store, session, toaster, beginRename),
    };
  }

  close(): void {
    this.active = null;
  }
}
