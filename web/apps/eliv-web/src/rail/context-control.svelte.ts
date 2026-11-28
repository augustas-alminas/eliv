/* oxlint-disable prefer-readonly-parameter-types -- manages rail context menu coordinates and closing */
import type { MenuEntry, Toaster } from 'veil-ui';
import type { SessionView, WorkbenchStore } from '$core';
import { sessionMenuEntries } from './rail-menu';

export interface RailContextState {
  readonly x: number;
  readonly y: number;
  readonly entries: readonly MenuEntry[];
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
    const x = Math.min(event.clientX, Math.max(8, globalThis.innerWidth - 220));
    const y = Math.min(event.clientY, Math.max(8, globalThis.innerHeight - 240));
    this.active = {
      x,
      y,
      entries: sessionMenuEntries(store, session, toaster, beginRename),
    };
  }

  close(): void {
    this.active = null;
  }
}
