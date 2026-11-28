/** A series drawn in a box 100 units wide and 100 high: the line's points, and where its latest value sits, both in
 * those units. The lowest value lies on the floor and the highest on the ceiling; a flat series runs through the
 * middle; a single value is a point with no line. */
export interface Spark {
  readonly points: string;
  readonly end: { readonly x: number; readonly y: number } | undefined;
}

export function spark(values: readonly number[]): Spark {
  const low = Math.min(...values);
  const range = Math.max(...values) - low;
  const at = values.map((value, index): readonly [number, number] => [
    values.length === 1 ? 100 : (index / (values.length - 1)) * 100,
    range === 0 ? 50 : 100 - ((value - low) / range) * 100,
  ]);
  const last = at.at(-1);
  return {
    points: values.length < 2 ? '' : at.map(([x, y]) => `${round(x)},${round(y)}`).join(' '),
    end: last === undefined ? undefined : { x: round(last[0]), y: round(last[1]) },
  };
}

/** The series in words, for a reader who cannot see the line. */
export function sparkSummary(values: readonly number[], format: (value: number) => string): string {
  const last = values.at(-1);
  if (last === undefined) return 'no values';
  return `min ${format(Math.min(...values))}, max ${format(Math.max(...values))}, last ${format(last)}`;
}

function round(value: number): number {
  return Math.round(value * 100) / 100;
}
