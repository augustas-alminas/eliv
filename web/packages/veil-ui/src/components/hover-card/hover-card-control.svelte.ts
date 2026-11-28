/* oxlint-disable prefer-readonly-parameter-types -- manages one shared top-layer hover surface and DOM anchor refs */
import { getContext, setContext, type Snippet } from 'svelte';
import { Anchored } from '../../core/anchor/anchored';
import type { Align, Side } from '../../core/anchor/place';

const CONTEXT_KEY = Symbol('vl-hover-card-context');
const DEFAULT_OPEN_DELAY_MS = 240;
const DEFAULT_CLOSE_DELAY_MS = 160;
const CHAIN_WINDOW_MS = 320;

export interface HoverCardOptions {
  /** Preferred side relative to the hovered trigger. Defaults to 'right'. */
  readonly side?: Side;
  /** Alignment along the trigger's cross-axis. Defaults to 'start'. */
  readonly align?: Align;
  /** Delay before opening from cold rest. Defaults to 240ms (0ms when chaining). */
  readonly openDelay?: number;
  /** Grace period allowing the pointer to bridge from trigger onto the card. Defaults to 160ms. */
  readonly closeDelay?: number;
}

export interface ActiveHoverCard {
  readonly anchor: Element;
  readonly render: Snippet;
  readonly side: Side;
  readonly align: Align;
}

/** Shared singleton controller for rich hover cards. Only one DOM surface exists across the entire app regardless of
 * how many list rows register triggers, keeping scroll and large lists fast. */
export class HoverCardCoordinator {
  active = $state.raw<ActiveHoverCard | null>(null);
  surface: HTMLElement | undefined;

  #anchored: Anchored | undefined;
  #openTimer: ReturnType<typeof setTimeout> | undefined;
  #closeTimer: ReturnType<typeof setTimeout> | undefined;
  #raf: number | undefined;
  #closedAt = Number.NEGATIVE_INFINITY;
  #keys = new AbortController();

  enter(anchor: Element, render: Snippet, options?: HoverCardOptions): void {
    this.#clearClose();
    const side = options?.side ?? 'right';
    const align = options?.align ?? 'start';
    const next: ActiveHoverCard = { anchor, render, side, align };

    // Already open or within the fast-chain window: switch immediately with zero delay.
    if (this.active !== null || performance.now() - this.#closedAt < CHAIN_WINDOW_MS) {
      this.#clearOpen();
      this.#present(next);
      return;
    }

    this.#clearOpen();
    const delay = options?.openDelay ?? DEFAULT_OPEN_DELAY_MS;
    this.#openTimer = setTimeout(() => {
      this.#openTimer = undefined;
      this.#present(next);
    }, delay);
  }

  /** Cancel a pending close while the pointer rests on the floating card itself. */
  hold(): void {
    this.#clearClose();
  }

  /** Schedule a short grace-period close when leaving a trigger or the card. */
  leave(closeDelay = DEFAULT_CLOSE_DELAY_MS): void {
    this.#clearOpen();
    if (this.active === null) return;
    this.#clearClose();
    this.#closeTimer = setTimeout(() => {
      this.#closeTimer = undefined;
      this.close(true);
    }, closeDelay);
  }

  /** Close immediately (e.g. on click, right-click, rename, or Escape). */
  close(chain = false): void {
    this.#clearOpen();
    this.#clearClose();
    if (this.#raf !== undefined) {
      cancelAnimationFrame(this.#raf);
      this.#raf = undefined;
    }
    if (this.active === null) return;
    this.active = null;
    this.#keys.abort();
    this.#anchored?.stop();
    if (this.surface?.matches(':popover-open') === true) this.surface.hidePopover();
    this.#closedAt = chain ? performance.now() : Number.NEGATIVE_INFINITY;
  }

  dispose(): void {
    this.close(false);
  }

  #present(next: ActiveHoverCard): void {
    const surface = this.surface;
    if (surface === undefined) return;
    const wasOpen = this.active !== null;
    this.active = next;
    if (!wasOpen) {
      if (!surface.matches(':popover-open')) surface.showPopover();
      this.#bindEscape();
    }
    this.#position(next, surface);
  }

  #position(next: ActiveHoverCard, surface: HTMLElement): void {
    if (this.#raf !== undefined) cancelAnimationFrame(this.#raf);
    this.#raf = requestAnimationFrame(() => {
      this.#raf = undefined;
      if (this.active !== next || !next.anchor.isConnected) return;
      const rect = next.anchor.getBoundingClientRect();
      if (rect.width === 0 || rect.height === 0) {
        this.close(false);
        return;
      }
      this.#anchored?.stop();
      this.#anchored = new Anchored({ side: next.side, align: next.align, gap: '--vl-tooltip-gap' });
      this.#anchored.start(next.anchor, surface);
    });
  }

  #bindEscape(): void {
    this.#keys.abort();
    this.#keys = new AbortController();
    window.addEventListener(
      'keydown',
      (event) => {
        if (event.key !== 'Escape') return;
        this.close(false);
      },
      { capture: true, signal: this.#keys.signal },
    );
  }

  #clearOpen(): void {
    if (this.#openTimer !== undefined) {
      clearTimeout(this.#openTimer);
      this.#openTimer = undefined;
    }
  }

  #clearClose(): void {
    if (this.#closeTimer !== undefined) {
      clearTimeout(this.#closeTimer);
      this.#closeTimer = undefined;
    }
  }
}

export function provideHoverCard(coordinator: HoverCardCoordinator): HoverCardCoordinator {
  return setContext(CONTEXT_KEY, coordinator);
}

export function useHoverCard(): HoverCardCoordinator {
  const coordinator = getContext<HoverCardCoordinator | undefined>(CONTEXT_KEY);
  if (coordinator === undefined) throw new Error('useHoverCard requires HoverCardHost above it');
  return coordinator;
}
