/* oxlint-disable prefer-readonly-parameter-types -- the chart reads key and pointer events */
import { draw, niceScale, reading, spread, xTicks, type ChartSeries, type Drawn, type Scale } from './chart';

/** What the chart reads from its owner. */
export interface ChartBinding {
  readonly x: () => readonly string[];
  readonly series: () => readonly ChartSeries[];
  readonly zero: () => boolean;
  readonly said: (value: number) => string;
}

/** The names at the lines' ends keep one label's height apart. */
const NAME_GAP = 18;
/** The room one name on the x axis needs, so a narrow plot names fewer points rather than running them together. */
const X_SLOT = 72;

/** A line chart's behaviour: its scale and lines, where each line's name sits, and a cursor that the pointer or the
 * arrow keys move across the points, reading every series there. */
export class ChartControl {
  cursor = $state<number>();
  height = $state(0);
  width = $state(0);
  readonly #bound: ChartBinding;

  readonly scale: Scale = $derived.by(() =>
    niceScale(
      this.#bound.series().flatMap((line) => line.values),
      this.#bound.zero(),
    ),
  );
  readonly drawn: readonly Drawn[] = $derived.by(() =>
    this.#bound.series().map((line) => draw(line.values, this.scale)),
  );
  /** Each name's top in pixels, beside its line's last figure and clear of the others. */
  readonly names: readonly number[] = $derived.by(() =>
    spread(
      this.drawn.map((line) => ((line.end?.y ?? 100) / 100) * this.height),
      NAME_GAP,
      this.height,
    ),
  );
  /** The points the x axis names: up to five, fewer where the plot is too narrow to hold them apart. */
  readonly ticks: readonly number[] = $derived.by(() =>
    xTicks(this.#bound.x().length, this.width === 0 ? 5 : Math.max(2, Math.min(5, Math.floor(this.width / X_SLOT)))),
  );
  /** The point the cursor reads, or the latest when it rests. */
  readonly at: number = $derived.by(() => this.cursor ?? Math.max(0, this.#bound.x().length - 1));
  readonly text: string = $derived.by(() =>
    reading(this.#bound.x()[this.at] ?? '', this.#bound.series(), this.at, this.#bound.said),
  );

  constructor(bound: ChartBinding) {
    this.#bound = bound;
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

  /** The nearest point to the pointer across the plot. */
  onPointer(event: PointerEvent): void {
    if (!(event.currentTarget instanceof HTMLElement)) return;
    const box = event.currentTarget.getBoundingClientRect();
    const count = this.#bound.x().length;
    const share = box.width === 0 ? 0 : (event.clientX - box.left) / box.width;
    this.cursor = count <= 1 ? 0 : Math.min(count - 1, Math.max(0, Math.round(share * (count - 1))));
  }

  rest(): void {
    this.cursor = undefined;
  }
}
