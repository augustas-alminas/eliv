/** The column under a point across the plot: each of `count` columns owns an equal slot, the first at the left. */
export function slotOf(share: number, count: number): number {
  if (count <= 0) return 0;
  return Math.min(count - 1, Math.max(0, Math.floor(share * count)));
}

/** A column's middle across the plot, as a share of its width: where its name and its readout sit. */
export const middleOf = (index: number, count: number): number => (count <= 0 ? 50 : ((index + 0.5) / count) * 100);

/** What the cursor reads at one column: its name and its figure. */
export const readingOf = (label: string, value: number | undefined, said: (value: number) => string): string =>
  `${label}: ${value === undefined ? 'no value' : said(value)}`;
