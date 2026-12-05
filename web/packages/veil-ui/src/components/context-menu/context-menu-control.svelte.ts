/* oxlint-disable prefer-readonly-parameter-types -- live DOM popover & keyboard controller */
import { place } from '../../core/anchor/place';
import type { MenuEntry } from '../menu/entry';

export interface ContextPoint {
  readonly x: number;
  readonly y: number;
}

/** Filters redundant leading, trailing, and consecutive separators from a context menu entry list. */
export function normalizeMenuEntries(entries: readonly MenuEntry[]): readonly MenuEntry[] {
  const out: MenuEntry[] = [];
  for (const entry of entries) {
    if (entry === 'separator') {
      if (out.length > 0 && out.at(-1) !== 'separator') out.push(entry);
    } else {
      out.push(entry);
    }
  }
  if (out.at(-1) === 'separator') out.pop();
  return out;
}

/** Computes fixed window placement for a pointer-anchored context menu, flipped inside the viewport. */
export function placeContextMenu(
  point: ContextPoint,
  surface: { readonly width: number; readonly height: number },
  viewport: { readonly width: number; readonly height: number },
  margin: number,
): { readonly top: number; readonly left: number } {
  const anchor = { top: point.y, left: point.x, width: 0, height: 0 };
  const spot = place(anchor, surface, viewport, { side: 'below', align: 'start', gap: 0, margin });
  return { top: spot.top, left: spot.left };
}

/** Drives a native popover context menu opened at any pointer coordinate with full keyboard navigation. */
export class ContextMenuControl {
  open = $state(false);
  label = $state('Actions');
  entries = $state.raw<readonly MenuEntry[]>([]);
  surface: HTMLElement | undefined;

  #point: ContextPoint = { x: 0, y: 0 };
  #follow = new AbortController();

  openEvent(event: MouseEvent, entries: readonly MenuEntry[], label = 'Actions'): void {
    const clean = normalizeMenuEntries(entries);
    if (clean.length === 0) return;
    event.preventDefault();
    event.stopPropagation();
    this.openAt(event.clientX, event.clientY, clean, label);
  }

  openAt(x: number, y: number, entries: readonly MenuEntry[], label = 'Actions'): void {
    const clean = normalizeMenuEntries(entries);
    if (clean.length === 0) return;
    this.#point = { x, y };
    this.entries = clean;
    this.label = label;
    if (this.surface === undefined) return;
    if (this.surface.matches(':popover-open')) this.surface.hidePopover();
    this.surface.showPopover();
  }

  close(): void {
    if (this.surface?.matches(':popover-open') === true) this.surface.hidePopover();
  }

  ontoggle = (event: ToggleEvent): void => {
    this.open = event.newState === 'open';
    if (!this.open) {
      this.#follow.abort();
      return;
    }
    requestAnimationFrame(() => {
      this.#place();
      this.#items()[0]?.focus();
    });
    this.#follow = new AbortController();
    const signal = this.#follow.signal;
    window.addEventListener(
      'resize',
      () => {
        this.close();
      },
      { signal },
    );
    window.addEventListener(
      'blur',
      () => {
        this.close();
      },
      { signal },
    );
  };

  onkeydown = (event: KeyboardEvent): void => {
    const items = this.#items();
    if (items.length === 0) return;
    const at = items.findIndex((item) => item === document.activeElement);
    const go = (index: number): void => {
      event.preventDefault();
      items.at(((index % items.length) + items.length) % items.length)?.focus();
    };
    if (event.key === 'ArrowDown') go(at + 1);
    else if (event.key === 'ArrowUp') go(at - 1);
    else if (event.key === 'Home') go(0);
    else if (event.key === 'End') go(items.length - 1);
    else if (event.key === 'Tab') this.close();
    else if (event.key.length === 1 && /\S/u.test(event.key)) {
      const letter = event.key.toLowerCase();
      const from = at + 1;
      const next = [...items.slice(from), ...items.slice(0, from)].find((item) =>
        (item.textContent ?? '').trim().toLowerCase().startsWith(letter),
      );
      next?.focus();
    }
  };

  #items(): HTMLElement[] {
    return [
      ...(this.surface?.querySelectorAll<HTMLElement>(
        ':is([role="menuitem"], [role="menuitemcheckbox"]):not(:disabled)',
      ) ?? []),
    ];
  }

  #place(): void {
    if (this.surface === undefined) return;
    const style = getComputedStyle(this.surface);
    const margin = Number(style.getPropertyValue('--vl-float-margin').trim().replace(/px$/u, '')) || 0;
    const own = this.surface.getBoundingClientRect();
    const spot = placeContextMenu(
      this.#point,
      { width: own.width, height: own.height },
      { width: window.innerWidth, height: window.innerHeight },
      margin,
    );
    this.surface.style.setProperty('--vl-ctx-top', `${String(spot.top)}px`);
    this.surface.style.setProperty('--vl-ctx-left', `${String(spot.left)}px`);
  }
}
