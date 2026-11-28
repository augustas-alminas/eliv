/* oxlint-disable prefer-readonly-parameter-types -- the chart reads key and pointer events */
import { niceScale, xTicks, type Scale } from '../../core/scale/scale';
import { readingOf, slotOf } from './columns';

/** What the chart reads from its owner. */
export interface ColumnsBinding {
  readonly x: () => readonly string[];
  readonly values: () => readonly (number | undefined)[];
  readonly whole: () => boolean;
  readonly said: (value: number) => string;
}

/** The room one name on the x axis needs, so a narrow plot names fewer columns rather than running them together. */
const X_SLOT = 72;

/** A column chart's behaviour: its scale from zero, the columns its axis names, and a cursor that the pointer or the
 * arrow keys move from column to column, reading each. */
export class ColumnsControl {
  cursor = $state<number>();
  width = $state(0);
  readonly scale: Scale;
  readonly ticks: readonly number[];
  /** The column the cursor reads, or the latest when it rests. */
  readonly at: number;
  readonly text: string;
  readonly #bound: ColumnsBinding;

  constructor(bound: ColumnsBinding) {
    this.#bound = bound;
    this.scale = $derived(niceScale(bound.values(), true, 4, bound.whole()));
    this.ticks = $derived(
      xTicks(bound.x().length, this.width === 0 ? 5 : Math.max(2, Math.min(5, Math.floor(this.width / X_SLOT)))),
    );
    this.at = $derived(this.cursor ?? Math.max(0, bound.x().length - 1));
    this.text = $derived(readingOf(bound.x()[this.at] ?? '', bound.values()[this.at], bound.said));
  }

  onKey(event: KeyboardEvent): void {
    const last = this.#bound.x().length - 1;
    const to =
      event.key === 'ArrowRight' || event.key === 'ArrowUp'
        ? this.at + 1
        : event.key === 'ArrowLeft' || event.key === 'ArrowDown'
          ? this.at - 1
          : event.key === 'Home'
            ? 0
            : event.key === 'End'
              ? last
              : null;
    if (to === null) return;
    event.preventDefault();
    this.cursor = Math.min(last, Math.max(0, to));
  }

  /** The column under the pointer. */
  onPointer(event: PointerEvent): void {
    if (!(event.currentTarget instanceof HTMLElement)) return;
    const box = event.currentTarget.getBoundingClientRect();
    this.cursor = slotOf(box.width === 0 ? 0 : (event.clientX - box.left) / box.width, this.#bound.x().length);
  }

  rest(): void {
    this.cursor = undefined;
  }
}
