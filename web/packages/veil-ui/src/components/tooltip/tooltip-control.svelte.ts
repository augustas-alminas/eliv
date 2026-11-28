/* oxlint-disable prefer-readonly-parameter-types -- the tip drives live elements and reads pointer, focus and key events */
import { Anchored } from '../../core/anchor/anchored';

/** How long the pointer stays on a trigger before its tip shows. */
const HOVER_DELAY_MS = 500;
/** Within this long of one tip closing, the next shows at once: a reader moving along a row of icon buttons. */
const CHAIN_MS = 300;
/** Triggers that act when pressed. A tap on one acts, so only keyboard focus shows its tip; a tap on anything else,
 * a time or a shortened hash, does nothing but show the tip, which is how a touch screen reaches it. */
const CONTROLS = 'button, a[href], input, select, textarea, summary, [role="button"], [role="link"]';

/** A tooltip's behaviour over a manual popover: shown after a short hover delay and at once on focus, hidden when the
 * pointer or focus leaves, on a press, and on Escape. It listens on the wrapper around the trigger, whatever the
 * trigger is, so any component can carry a tip. */
export class TooltipControl {
  tip: HTMLElement | undefined;
  static #closedAt = Number.NEGATIVE_INFINITY;
  readonly #anchored = new Anchored({ side: 'above', align: 'center', gap: '--vl-tooltip-gap' });
  #wrap: HTMLElement | undefined;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #keys = new AbortController();
  #shown = false;

  /** The wrapper's attachment: listens for as long as the wrapper stands, and closes the tip when it goes. */
  attach = (wrap: HTMLElement): (() => void) => {
    this.#wrap = wrap;
    const listening = new AbortController();
    const { signal } = listening;
    wrap.addEventListener('pointerover', this.#hover, { signal });
    wrap.addEventListener('pointerout', this.#leave, { signal });
    wrap.addEventListener(
      'pointerdown',
      () => {
        this.hide(false);
      },
      { signal },
    );
    wrap.addEventListener('focusin', this.#focus, { signal });
    wrap.addEventListener('focusout', this.#leave, { signal });
    return () => {
      listening.abort();
      this.hide();
    };
  };

  show(): void {
    this.#cancel();
    const anchor = this.#wrap?.firstElementChild;
    if (this.#shown || anchor === null || anchor === undefined || this.tip === undefined) return;
    this.#shown = true;
    this.tip.showPopover();
    this.#anchored.start(anchor, this.tip);
    // Escape closes the tip first and nothing else: a dialog or a card the trigger sits in stays open.
    this.#keys = new AbortController();
    window.addEventListener(
      'keydown',
      (event) => {
        if (event.key !== 'Escape') return;
        event.preventDefault();
        event.stopPropagation();
        this.hide(false);
      },
      { capture: true, signal: this.#keys.signal },
    );
  }

  /** Leaving a trigger lets the next tip show at once; a tip put away on purpose, by Escape or a press, does not. */
  hide(chain = true): void {
    this.#cancel();
    if (!this.#shown) return;
    this.#shown = false;
    this.#keys.abort();
    this.#anchored.stop();
    if (this.tip?.matches(':popover-open') === true) this.tip.hidePopover();
    TooltipControl.#closedAt = chain ? performance.now() : Number.NEGATIVE_INFINITY;
  }

  /** The delay runs from entering the trigger; moving between its own parts keeps it running. */
  readonly #hover = (event: PointerEvent): void => {
    if (event.pointerType === 'touch' || this.#shown || this.#timer !== undefined) return;
    if (performance.now() - TooltipControl.#closedAt < CHAIN_MS) this.show();
    else
      this.#timer = setTimeout(() => {
        this.show();
      }, HOVER_DELAY_MS);
  };

  #cancel(): void {
    clearTimeout(this.#timer);
    this.#timer = undefined;
  }

  readonly #focus = (event: FocusEvent): void => {
    const target = event.target;
    if (!(target instanceof Element)) return;
    if (target.matches(':focus-visible') || !target.matches(CONTROLS)) this.show();
  };

  /** Pointer or focus moving to somewhere outside the trigger; moving between its own parts is not leaving. */
  readonly #leave = (event: PointerEvent | FocusEvent): void => {
    const next = event.relatedTarget;
    if (!(next instanceof Node) || this.#wrap?.contains(next) !== true) this.hide();
  };
}
