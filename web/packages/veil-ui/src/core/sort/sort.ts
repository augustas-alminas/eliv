/* oxlint-disable prefer-readonly-parameter-types -- rows are the caller's own type, read and never written */

/** How a table is sorted: one column, one direction. */
export interface SortState {
  readonly key: string;
  readonly direction: 'ascending' | 'descending';
}

/** The rows in the column's order, a stable sort that never moves the caller's array. */
export function sorted<T>(
  rows: readonly T[],
  state: SortState | null,
  compare: ((a: T, b: T) => number) | undefined,
): readonly T[] {
  if (state === null || compare === undefined) return rows;
  const sign = state.direction === 'ascending' ? 1 : -1;
  return rows
    .map((row, index) => ({ row, index }))
    .toSorted((a, b) => sign * compare(a.row, b.row) || a.index - b.index)
    .map(({ row }) => row);
}

/** The state after a press on a column's head: a new column starts ascending, the same column flips. */
export function nextSort(state: SortState | null, key: string): SortState {
  if (state?.key !== key) return { key, direction: 'ascending' };
  return { key, direction: state.direction === 'ascending' ? 'descending' : 'ascending' };
}

const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });

/** Text in reading order: case-insensitive, numbers inside names by value ("run 9" before "run 10"). */
export function byText(a: string, b: string): number {
  return collator.compare(a, b);
}
