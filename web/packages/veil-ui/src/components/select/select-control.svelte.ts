/* oxlint-disable prefer-readonly-parameter-types -- drives live popover positioning and keyboard navigation for Select */
import { place } from '../../core/anchor/place';

/** Popover listbox controller for `Select`: anchored below/above the trigger, sized at least as wide as the trigger,
 *  with keyboard navigation, typeahead, and light dismiss via the native Popover API. */
export class SelectControl {
  open = $state(false);
  trigger: HTMLElement | undefined;
  surface: HTMLElement | undefined;
  #follow = new AbortController();

  ontoggle = (event: ToggleEvent): void => {
    this.open = event.newState === 'open';
    if (!this.open) {
      this.#follow.abort();
      return;
    }
    this.#place();
    const selected = this.surface?.querySelector<HTMLElement>('[role="option"][aria-selected="true"]:not(:disabled)');
    (selected ?? this.#items()[0])?.focus();
    this.#follow = new AbortController();
    const options = { capture: true, passive: true, signal: this.#follow.signal };
    window.addEventListener('scroll', this.#place, options);
    window.addEventListener('resize', this.#place, options);
    window.addEventListener(
      'blur',
      () => {
        this.close();
      },
      { signal: this.#follow.signal },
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

  close(): void {
    this.surface?.hidePopover();
  }

  #items(): HTMLElement[] {
    return [...(this.surface?.querySelectorAll<HTMLElement>('[role="option"]:not(:disabled)') ?? [])];
  }

  readonly #place = (): void => {
    if (this.trigger === undefined || this.surface === undefined) return;
    const triggerRect = this.trigger.getBoundingClientRect();
    this.surface.style.setProperty('--vl-select-min-w', `${String(Math.round(triggerRect.width))}px`);
    const style = getComputedStyle(this.surface);
    const px = (name: string): number => Number(style.getPropertyValue(name).trim().replace(/px$/u, '')) || 0;
    const own = this.surface.getBoundingClientRect();
    const spot = place(
      triggerRect,
      { width: own.width, height: own.height },
      { width: window.innerWidth, height: window.innerHeight },
      { side: 'below', align: 'start', gap: px('--vl-popover-gap'), margin: px('--vl-float-margin') },
    );
    this.surface.style.setProperty('--vl-select-top', `${String(spot.top)}px`);
    this.surface.style.setProperty('--vl-select-left', `${String(spot.left)}px`);
  };
}
