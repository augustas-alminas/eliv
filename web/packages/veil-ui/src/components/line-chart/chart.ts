/* oxlint-disable prefer-readonly-parameter-types -- the series records are only read; the rule counts their arrays of
   optional figures as writable */

import { yOf, type Scale } from '../../core/scale/scale';

export { niceScale, xTicks, yOf, type Scale } from '../../core/scale/scale';

export interface ChartSeries {
  readonly key: string;
  /** Named at the line's end: "p95". */
  readonly label: string;
  /** One figure per point on the x axis, oldest first; undefined where there is none, which breaks the line. */
  readonly values: readonly (number | undefined)[];
}

/** A point's place across the plot, as a share of its width. */
export function xOf(index: number, count: number): number {
  return count <= 1 ? 50 : (index / (count - 1)) * 100;
}

export interface Drawn {
  /** The runs of two or more points, each a polyline's points in the plot's 100 by 100 box. */
  readonly runs: readonly string[];
  /** Points with no neighbour to join, drawn as marks. */
  readonly lone: readonly { readonly x: number; readonly y: number }[];
  /** The last figure and where it sits, or undefined when the series has none. */
  readonly end: { readonly x: number; readonly y: number; readonly value: number } | undefined;
}

const round = (value: number): number => Math.round(value * 100) / 100;

/** A series as it is drawn: broken where a figure is missing, its lone points marked, its last figure found. */
export function draw(values: readonly (number | undefined)[], scale: Scale): Drawn {
  const runs: string[] = [];
  const lone: { x: number; y: number }[] = [];
  let run: (readonly [number, number])[] = [];
  const close = (): void => {
    const [only] = run;
    if (run.length > 1) runs.push(run.map(([x, y]) => `${String(round(x))},${String(round(y))}`).join(' '));
    else if (only !== undefined) lone.push({ x: round(only[0]), y: round(only[1]) });
    run = [];
  };
  values.forEach((value, index) => {
    if (value === undefined) close();
    else run.push([xOf(index, values.length), yOf(value, scale)]);
  });
  close();
  const last = values.findLastIndex((value) => value !== undefined);
  const value = values[last];
  const end = value === undefined ? value : { x: round(xOf(last, values.length)), y: round(yOf(value, scale)), value };
  return { runs, lone, end };
}

/** The names at the lines' ends, pushed apart until none sits nearer than `gap` to the next, and kept within
 * `height`; all in pixels, returned in the order given. */
export function spread(ys: readonly number[], gap: number, height: number): number[] {
  const order = ys.map((y, index) => ({ y, index })).toSorted((a, b) => a.y - b.y);
  for (let at = 1; at < order.length; at += 1) {
    const [before, here] = [order[at - 1], order[at]];
    if (before !== undefined && here !== undefined) here.y = Math.max(here.y, before.y + gap);
  }
  const last = order.at(-1);
  if (last !== undefined) last.y = Math.min(last.y, height);
  for (let at = order.length - 2; at >= 0; at -= 1) {
    const [here, after] = [order[at], order[at + 1]];
    if (here !== undefined && after !== undefined) here.y = Math.max(0, Math.min(here.y, after.y - gap));
  }
  const placed: number[] = Array.from({ length: ys.length }, () => 0);
  for (const { y, index } of order) placed[index] = y;
  return placed;
}

/** What the cursor reads at one point: its name, then every series' figure there. */
export function reading(
  label: string,
  series: readonly ChartSeries[],
  index: number,
  said: (value: number) => string,
): string {
  const figures = series.map((line) => {
    const value = line.values[index];
    return `${line.label} ${value === undefined ? 'no value' : said(value)}`;
  });
  return `${label}: ${figures.join(', ')}`;
}

/** The chart's key in words: its unit, where its axis starts when that is not zero, and the marked point. */
export function chartKey(parts: {
  readonly unit?: string | undefined;
  readonly floor?: string | undefined;
  readonly note?: string | undefined;
}): string {
  return [
    parts.unit,
    parts.floor === undefined ? undefined : `axis from ${parts.floor}`,
    parts.note === undefined ? undefined : `marked: ${parts.note}`,
  ]
    .filter((part) => part !== undefined)
    .join(' · ');
}
