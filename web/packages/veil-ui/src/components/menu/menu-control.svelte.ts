/* oxlint-disable prefer-readonly-parameter-types -- the menu drives live elements and handles toggle and keyboard events */
import { place } from '../../core/anchor/place';

/** A menu's behaviour over the native popover, which already gives light dismiss and Escape: placement under the
 * trigger by the shared anchor rule, flipped and held inside the window; focus on the first item when it opens; arrow keys, Home and End between
 * items, and a typed letter to the next item it starts. Closing returns focus to the trigger natively, and only when focus was inside: a click elsewhere keeps its own. */
export class MenuControl {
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
    this.#items()[0]?.focus();
    // A fixed surface keeps its window position, so it follows its trigger while the page or a pane scrolls.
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
    const at = items.findIndex((item) => item === document.activeElement);
    const go = (index: number): void => {
      event.preventDefault();
      items.at(((index % items.length) + items.length) % items.length)?.focus();
    };
    if (event.key === 'ArrowDown') go(at + 1);
    else if (event.key === 'ArrowUp') go(at - 1);
    else if (event.key === 'Home') go(0);
    else if (event.key === 'End') go(items.length - 1);
    // Closing hands focus back to the trigger before the Tab's own move, so focus goes on to what follows the menu.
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
    return [
      ...(this.surface?.querySelectorAll<HTMLElement>(
        ':is([role="menuitem"], [role="menuitemcheckbox"]):not(:disabled)',
      ) ?? []),
    ];
  }

  readonly #place = (): void => {
    if (this.trigger === undefined || this.surface === undefined) return;
    const style = getComputedStyle(this.surface);
    const px = (name: string): number => Number(style.getPropertyValue(name).trim().replace(/px$/u, '')) || 0;
    const own = this.surface.getBoundingClientRect();
    const spot = place(
      this.trigger.getBoundingClientRect(),
      { width: own.width, height: own.height },
      { width: window.innerWidth, height: window.innerHeight },
      { side: 'below', align: 'start', gap: px('--vl-popover-gap'), margin: px('--vl-float-margin') },
    );
    this.surface.style.setProperty('--vl-menu-top', `${String(spot.top)}px`);
    this.surface.style.setProperty('--vl-menu-left', `${String(spot.left)}px`);
  };
}
