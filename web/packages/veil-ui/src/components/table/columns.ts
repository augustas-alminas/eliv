/* A table's columns, in a module of their own so that tools reading only TypeScript see their types too. */
/** One column of a table. */
export interface Column<T> {
  readonly key: string;
  readonly label: string;
  /** A figure: right-aligned, tabular mono. */
  readonly num?: boolean;
  /** An identifier or a hash in mono. */
  readonly mono?: boolean;
  /** As narrow as its content. */
  readonly fit?: boolean;
  readonly nowrap?: boolean;
  /** Dropped below the compact width, for columns a phone can do without. */
  readonly hideNarrow?: boolean;
  /** A hairline before this column: the first column of a group in a two-level head. */
  readonly groupStart?: boolean;
  /** The order this column sorts in; a column without one is not sortable. */
  readonly sort?: (a: T, b: T) => number;
  /** A class on every cell of the column, its head's included, for a screen's own rule about it: `app-col-source`. */
  readonly class?: string;
}

/** A head over several columns, in a two-level head. */
export interface ColumnGroup {
  readonly label: string;
  readonly span: number;
  readonly note?: string;
}
