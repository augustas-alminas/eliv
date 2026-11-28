/* oxlint-disable prefer-readonly-parameter-types -- the card drives live elements and handles toggle and focus events */
import { Anchored } from '../../core/anchor/anchored';

const FOCUSABLE = 'input, select, textarea, button, a[href], [tabindex]:not([tabindex="-1"])';

/** A card's behaviour over the native popover, which already gives light dismiss and Escape: placement under its
 * trigger, flipped and held inside the window; focus on the first control when it opens; closed when focus moves on
 * past it or into a nested iframe. Closing returns focus to the trigger natively, and only when focus was inside. */
export class PopoverControl {
  open = $state(false);
  trigger: HTMLElement | undefined;
  surface: HTMLElement | undefined;
  readonly #align: () => 'start' | 'end';
  readonly #onOpen: (() => (() => void) | undefined) | undefined;
  #anchored: Anchored | undefined;
  #dismiss = new AbortController();

  constructor(align: () => 'start' | 'end', onOpen?: () => (() => void) | undefined) {
    this.#align = align;
    this.#onOpen = onOpen;
  }

  ontoggle = (event: ToggleEvent): void => {
    this.open = event.newState === 'open';
    this.#anchored?.stop();
    this.#dismiss.abort();
    if (!this.open || this.trigger === undefined || this.surface === undefined) return;
    this.#onOpen?.()?.();
    this.#anchored = new Anchored({ side: 'below', align: this.#align(), gap: '--vl-popover-gap' });
    this.#anchored.start(this.trigger, this.surface);
    this.#dismiss = new AbortController();
    const { signal } = this.#dismiss;
    globalThis.addEventListener('blur', this.close, { signal });
    document.addEventListener('pointerdown', this.#onOutsidePointer, { capture: true, signal });
    const first = this.surface.querySelector<HTMLElement>(FOCUSABLE) ?? this.surface;
    first.focus();
  };

  /** Tab past the card's last control leaves it: the card closes, as a menu does. A click on its own ground moves
   * focus nowhere and keeps it open. */
  onfocusout = (event: FocusEvent): void => {
    const next = event.relatedTarget;
    if (!(next instanceof Node) || this.surface?.contains(next) === true || next === this.trigger) return;
    this.close();
  };

  close = (): void => {
    if (this.surface?.matches(':popover-open') === true) this.surface.hidePopover();
  };

  readonly #onOutsidePointer = (event: PointerEvent): void => {
    const target = event.target;
    if (!(target instanceof Node)) return;
    if (this.surface?.contains(target) === true || this.trigger?.contains(target) === true) return;
    this.close();
  };
}
