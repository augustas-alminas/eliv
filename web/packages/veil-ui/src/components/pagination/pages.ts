/** The rows one page shows, counted from 1, and how many pages there are. An empty set is one empty page. */
export interface Span {
  readonly from: number;
  readonly to: number;
  readonly pages: number;
}

export function span(page: number, size: number, total: number): Span {
  const pages = Math.max(1, Math.ceil(total / size));
  const at = Math.min(Math.max(1, page), pages);
  return { from: total === 0 ? 0 : (at - 1) * size + 1, to: Math.min(at * size, total), pages };
}

/** The page that still holds the row a reader was at when the page size changes: the first row of the old page. */
export function pageHolding(row: number, size: number): number {
  return Math.max(1, Math.ceil(row / size));
}

const count = new Intl.NumberFormat('en');

/** "1–50 of 312", "0 of 0" for nothing; thousands grouped. */
export function rangeLabel({ from, to }: Span, total: number): string {
  if (total === 0) return '0 of 0';
  return `${count.format(from)}–${count.format(to)} of ${count.format(total)}`;
}
