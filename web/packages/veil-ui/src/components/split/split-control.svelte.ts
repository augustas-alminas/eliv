/* oxlint-disable prefer-readonly-parameter-types -- the control holds a live element to move focus to */
import { getContext, setContext } from 'svelte';

const KEY = Symbol('vl-split');

/** The narrowest a resized list may be, and the room it must leave its record. */
const LIST_MIN = 200;
const DETAIL_MIN = 360;
/** How far an arrow key moves the divider. */
const KEY_STEP = 16;
const ENDS = ['pointerup', 'pointercancel', 'lostpointercapture'] as const;

/** The width from which a split shows its list and its record side by side, as a media query; split.css's narrow
 * rule takes the widths below it. */
export const TWO_PANES = '(min-width: 900px)';

/** Which pane a narrow window shows: the list, or the record picked from it; wide windows show both, and a resizable
 * split remembers where the reader put the divider for as long as the view lives. */
export class SplitControl {
  showing = $state<'list' | 'detail'>('list');
  #back: HTMLElement | undefined;
  #list: HTMLElement | undefined;

  /** A split opened on a record shows it first on a narrow window. */
  constructor(first: 'list' | 'detail' = 'list') {
    this.showing = first;
  }

  bindBack(element: HTMLElement): void {
    this.#back = element;
  }

  bindList(element: HTMLElement): void {
    this.#list = element;
  }

  /** Follows the view's record as the address changes it: a record named shows, a record gone returns the list.
   * Focus is the view's to place, since only it knows what replaced the record. */
  follow(opened: boolean): void {
    this.showing = opened ? 'detail' : 'list';
  }

  /** The way back from a record: the list again, with focus on the record it came from, else its first. */
  back(): void {
    this.showList();
    queueMicrotask(() => {
      const list = this.#list;
      (
        list?.querySelector<HTMLElement>('[aria-current="true"]') ?? list?.querySelector<HTMLElement>('button')
      )?.focus();
    });
  }

  showDetail(): void {
    this.showing = 'detail';
    queueMicrotask(() => this.#back?.focus());
  }

  showList(): void {
    this.showing = 'list';
  }

  /** The width the reader gave the list by moving the divider, kept as a preference; until then the layout's own. */
  width = $state<number | null>(null);
  /** The list's drawn width, which the divider reports to a screen reader before anything has moved it. */
  shown = $state(LIST_MIN);
  bounds = $state({ min: LIST_MIN, max: LIST_MIN });
  #split: HTMLElement | undefined;

  /** Watches the split and its list, so the divider's bounds and value are true from the first frame. */
  observe(element: HTMLElement): () => void {
    this.#split = element;
    const observer = new ResizeObserver(() => {
      this.#measure();
    });
    observer.observe(element);
    const list = element.querySelector('.vl-split-list');
    if (list !== null) observer.observe(list);
    return () => {
      observer.disconnect();
    };
  }

  #measure(): DOMRect | undefined {
    const rect = this.#split?.getBoundingClientRect();
    if (rect !== undefined) this.bounds = { min: LIST_MIN, max: Math.max(LIST_MIN, rect.width - DETAIL_MIN) };
    const list = this.#split?.querySelector('.vl-split-list')?.getBoundingClientRect().width;
    if (list !== undefined) this.shown = Math.round(list);
    return rect;
  }

  /** The reader's width as the window allows it now: a narrower window takes room back so the record keeps its
   * minimum, and a wider one gives the preference back. */
  get drawn(): number | null {
    return this.width === null ? null : Math.min(this.width, this.bounds.max);
  }

  #set(width: number): void {
    this.width = Math.round(Math.min(this.bounds.max, Math.max(this.bounds.min, width)));
  }

  onpointerdown = (event: PointerEvent): void => {
    const rect = this.#measure();
    const handle = event.currentTarget;
    if (rect === undefined || !(handle instanceof HTMLElement)) return;
    event.preventDefault();
    handle.setPointerCapture(event.pointerId);
    const move = (next: PointerEvent): void => {
      this.#set(next.clientX - rect.left);
    };
    // A drag ends however the pointer leaves: released, cancelled by the system, or its capture lost.
    const end = (): void => {
      handle.removeEventListener('pointermove', move);
      for (const type of ENDS) handle.removeEventListener(type, end);
    };
    handle.addEventListener('pointermove', move);
    for (const type of ENDS) handle.addEventListener(type, end);
  };

  onkeydown = (event: KeyboardEvent): void => {
    const rect = this.#measure();
    if (rect === undefined) return;
    const from = this.drawn ?? this.shown;
    const to =
      event.key === 'ArrowLeft'
        ? from - KEY_STEP
        : event.key === 'ArrowRight'
          ? from + KEY_STEP
          : event.key === 'Home'
            ? this.bounds.min
            : event.key === 'End'
              ? this.bounds.max
              : null;
    if (to === null) return;
    event.preventDefault();
    this.#set(to);
  };
}

export function provideSplit(control: SplitControl): SplitControl {
  return setContext(KEY, control);
}

export function useSplit(): SplitControl | undefined {
  return getContext<SplitControl | undefined>(KEY);
}
