/* oxlint-disable prefer-readonly-parameter-types -- it moves focus between live buttons */
import { tick } from 'svelte';
import { pageHolding, span } from './pages';

export interface PageState {
  readonly page: number;
  readonly size: number;
  readonly total: number;
}

/** Paging's moves: a step keeps focus on the steps when the button pressed turns disabled at an end, which would
 * otherwise drop focus to the page; a new page size keeps the reader's first row in view. */
export class PagesControl {
  steps: HTMLElement | undefined;
  readonly #read: () => PageState;
  readonly #write: (page: number, size: number) => void;

  constructor(read: () => PageState, write: (page: number, size: number) => void) {
    this.#read = read;
    this.#write = write;
  }

  go(page: number): void {
    const { size } = this.#read();
    const held = this.steps?.contains(document.activeElement) === true;
    this.#write(page, size);
    if (!held) return;
    void tick().then(() => {
      if (this.steps?.contains(document.activeElement) === true) return;
      this.steps?.querySelector<HTMLElement>('button:not(:disabled)')?.focus();
    });
  }

  resize(size: number): void {
    const { page, size: before, total } = this.#read();
    this.#write(pageHolding(Math.max(1, span(page, before, total).from), size), size);
  }
}
