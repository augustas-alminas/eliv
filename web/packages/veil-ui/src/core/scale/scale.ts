/* The scales the charts share: round ticks over a set of figures, a figure's height on them, and which points an
   axis names. */

export interface Scale {
  readonly min: number;
  readonly max: number;
  readonly ticks: readonly number[];
}

/** The round steps a scale counts in, each with the share of a power of ten under which it is the nearest. */
const STEPS: readonly (readonly [below: number, step: number])[] = [
  [1.5, 1],
  [2.25, 2],
  [3.5, 2.5],
  [7.5, 5],
];
/** A count of whole things (files, events) never steps by 2.5, or no tick would read 2.5 files. */
const WHOLE_STEPS: readonly (readonly [below: number, step: number])[] = [
  [1.5, 1],
  [3.5, 2],
  [7.5, 5],
];

/** A tick step a reader can count in: 1, 2, 2.5 or 5 times a power of ten, whichever lies nearest `raw`, so the
 * scale keeps about the ticks asked for rather than rounding up to too few. A whole count steps by one at least. */
function niceStep(raw: number, whole: boolean): number {
  if (whole && raw <= 1) return 1;
  const power = 10 ** Math.floor(Math.log10(raw));
  const share = raw / power;
  return ((whole ? WHOLE_STEPS : STEPS).find(([below]) => share < below)?.[1] ?? 10) * power;
}

/** A scale with round ticks that holds every figure: from zero when `zero`, a quantity's honest floor, otherwise from
 * the round tick under the lowest figure; `whole` for a count of things, whose ticks are whole numbers. */
export function niceScale(values: readonly (number | undefined)[], zero: boolean, count = 4, whole = false): Scale {
  const present = values.filter((value): value is number => value !== undefined && Number.isFinite(value));
  if (present.length === 0) return { min: 0, max: 1, ticks: [0, 1] };
  let low = Math.min(...present);
  let high = Math.max(...present);
  if (zero) [low, high] = [Math.min(0, low), Math.max(0, high)];
  if (high === low) high = low + (low === 0 ? 1 : Math.abs(low) / 2);
  const step = niceStep((high - low) / count, whole);
  const digits = Math.max(0, 1 - Math.floor(Math.log10(step)));
  const min = Math.floor(low / step) * step;
  const max = Math.ceil(high / step) * step;
  const ticks: number[] = [];
  for (let tick = min; tick <= max + step / 2; tick += step) ticks.push(Number(tick.toFixed(digits)));
  return { min: ticks[0] ?? min, max: ticks.at(-1) ?? max, ticks };
}

/** A figure's height as a share of the plot from its top: 0 at the scale's top, 100 at its floor. */
export function yOf(value: number, scale: Scale): number {
  return 100 - ((value - scale.min) / (scale.max - scale.min)) * 100;
}

/** Which points the x axis names: the first, the last, and evenly between, never more than `most`. */
export function xTicks(count: number, most = 5): number[] {
  if (count <= most) return Array.from({ length: count }, (_, index) => index);
  const step = (count - 1) / (most - 1);
  return Array.from({ length: most }, (_, index) => Math.round(index * step));
}
