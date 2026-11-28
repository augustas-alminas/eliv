/* oxlint-disable prefer-readonly-parameter-types -- the frame holds live elements and handles keyboard events */
import { getContext, setContext } from 'svelte';

const KEY = Symbol('vl-frame');

/** The frame's drawer: below the drawer width the sidebar slides over the page, and focus goes with it. */
export class Frame {
  open = $state(false);
  readonly navId: string;
  #toggle: HTMLElement | null = null;
  #nav: HTMLElement | null = null;

  constructor(navId: string) {
    this.navId = navId;
  }

  /** The toggle registers itself, so focus can return to it when the drawer closes. */
  bindToggle(element: HTMLElement): void {
    this.#toggle = element;
  }

  bindNav(element: HTMLElement): void {
    this.#nav = element;
  }

  toggle(): void {
    if (this.open) this.close();
    else this.show();
  }

  show(): void {
    this.open = true;
    queueMicrotask(() => this.#nav?.querySelector<HTMLElement>('a, button')?.focus());
  }

  close(): void {
    if (!this.open) return;
    this.open = false;
    this.#toggle?.focus();
  }

  onkeydown = (event: KeyboardEvent): void => {
    if (event.key === 'Escape' && this.open) {
      event.preventDefault();
      this.close();
    }
  };
}

export function provideFrame(frame: Frame): Frame {
  return setContext(KEY, frame);
}

/** The frame a component sits in, or none: a TopBar or a NavItem also works outside an AppFrame. */
export function useFrame(): Frame | undefined {
  return getContext<Frame | undefined>(KEY);
}
