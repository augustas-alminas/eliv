/* oxlint-disable prefer-readonly-parameter-types -- it places live elements */
import { place, type PlaceOptions } from './place';

/** A length token as the page resolves it, "8px", in pixels. A token that is missing fails loudly. */
function pixels(value: string): number {
  const length = Number(value.trim().replace(/px$/u, ''));
  if (value.trim() === '' || Number.isNaN(length)) throw new Error(`not a length in pixels: "${value}"`);
  return length;
}

export interface AnchorOptions extends Pick<PlaceOptions, 'side' | 'align'> {
  /** The token holding the gap between anchor and surface, read from the surface: '--vl-tooltip-gap'. */
  readonly gap: string;
}

/** Holds a fixed surface beside its anchor. A surface in the top layer keeps its window position while the page or a
 * pane scrolls under it, so it is placed again on every scroll and resize until it is let go. The gap and the window
 * margin are tokens, read once when it starts. `data-side` marks a placed surface and leaves when it is let go, so a
 * sheet can keep a surface hidden for the frame between showing and being placed. */
export class Anchored {
  readonly #options: AnchorOptions;
  #follow = new AbortController();
  #anchor: Element | undefined;
  #surface: HTMLElement | undefined;
  #gap = 0;
  #margin = 0;

  constructor(options: AnchorOptions) {
    this.#options = options;
  }

  start(anchor: Element, surface: HTMLElement): void {
    this.stop();
    this.#anchor = anchor;
    this.#surface = surface;
    const style = getComputedStyle(surface);
    this.#gap = pixels(style.getPropertyValue(this.#options.gap));
    this.#margin = pixels(style.getPropertyValue('--vl-float-margin'));
    this.#place();
    this.#follow = new AbortController();
    const listen = { capture: true, passive: true, signal: this.#follow.signal };
    window.addEventListener('scroll', this.#place, listen);
    window.addEventListener('resize', this.#place, listen);
  }

  stop(): void {
    this.#follow.abort();
    if (this.#surface !== undefined) delete this.#surface.dataset['side'];
  }

  readonly #place = (): void => {
    if (this.#anchor === undefined || this.#surface === undefined) return;
    const view = { width: document.documentElement.clientWidth, height: window.innerHeight };
    const { top, left, side } = place(
      this.#anchor.getBoundingClientRect(),
      this.#surface.getBoundingClientRect(),
      view,
      {
        side: this.#options.side,
        align: this.#options.align,
        gap: this.#gap,
        margin: this.#margin,
      },
    );
    this.#surface.style.setProperty('--vl-float-top', `${top}px`);
    this.#surface.style.setProperty('--vl-float-left', `${left}px`);
    this.#surface.dataset['side'] = side;
  };
}
