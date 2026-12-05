/* oxlint-disable prefer-readonly-parameter-types -- live pointer resize controller */
import type { IconName } from '../icon';

export interface ActivityRailItem {
  readonly id: string;
  readonly label: string;
  readonly icon: IconName;
  readonly badge?: string | number | undefined;
}

export function clampPaneWidth(width: number, min: number, max: number): number {
  if (!Number.isFinite(width)) return min;
  return Math.round(Math.min(max, Math.max(min, width)));
}

export function nextActivitySelection(current: string | null, clicked: string): string | null {
  return current === clicked ? null : clicked;
}

export class ActivityRailControl {
  resizing = $state(false);
  #startX = 0;
  #startWidth = 0;

  startResize(
    event: PointerEvent,
    side: 'left' | 'right',
    currentWidth: number,
    minWidth: number,
    maxWidth: number,
    onWidth: (next: number) => void,
  ): void {
    event.preventDefault();
    const target = event.currentTarget instanceof HTMLElement ? event.currentTarget : null;
    this.resizing = true;
    this.#startX = event.clientX;
    this.#startWidth = currentWidth;
    try {
      target?.setPointerCapture(event.pointerId);
    } catch {
      // Ignore synthetic events without an active pointer.
    }
    const onMove = (move: PointerEvent): void => {
      const delta = side === 'left' ? move.clientX - this.#startX : this.#startX - move.clientX;
      onWidth(clampPaneWidth(this.#startWidth + delta, minWidth, maxWidth));
    };
    const stop = (): void => {
      this.resizing = false;
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', stop);
      window.removeEventListener('pointercancel', stop);
    };
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', stop);
    window.addEventListener('pointercancel', stop);
  }

  onSeparatorKey(
    event: KeyboardEvent,
    side: 'left' | 'right',
    currentWidth: number,
    minWidth: number,
    maxWidth: number,
    onWidth: (next: number) => void,
  ): void {
    const step = event.shiftKey ? 40 : 16;
    const sign = side === 'left' ? 1 : -1;
    if (event.key === 'ArrowRight') {
      event.preventDefault();
      onWidth(clampPaneWidth(currentWidth + step * sign, minWidth, maxWidth));
    } else if (event.key === 'ArrowLeft') {
      event.preventDefault();
      onWidth(clampPaneWidth(currentWidth - step * sign, minWidth, maxWidth));
    }
  }
}
