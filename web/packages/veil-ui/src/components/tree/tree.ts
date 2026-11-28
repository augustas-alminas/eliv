/* oxlint-disable prefer-readonly-parameter-types -- the open set and the rows are only read; the rule counts a
   ReadonlySet, and records holding one, as writable */
import type { IconName } from '../icon/glyphs';

export interface TreeItem {
  readonly id: string;
  readonly label: string;
  /** A branch has children, even none yet; a leaf has no list at all. */
  readonly children?: readonly TreeItem[];
  /** A short fact after the label: a size, a count. */
  readonly meta?: string;
  readonly icon?: IconName;
}

/** One line a reader can see, with what a screen reader is told about its place. */
export interface TreeRow {
  readonly item: TreeItem;
  readonly level: number;
  readonly setSize: number;
  readonly position: number;
  readonly parent: string | undefined;
  readonly branch: boolean;
}

/** The rows a reader can see: every root, and the children of each open branch, in reading order. */
export function visibleRows(items: readonly TreeItem[], open: ReadonlySet<string>): TreeRow[] {
  const rows: TreeRow[] = [];
  const walk = (siblings: readonly TreeItem[], level: number, parent?: string): void => {
    siblings.forEach((item, index) => {
      const branch = item.children !== undefined;
      rows.push({ item, level, setSize: siblings.length, position: index + 1, parent, branch });
      if (branch && open.has(item.id)) walk(item.children ?? [], level + 1, item.id);
    });
  };
  walk(items, 1);
  return rows;
}

/** What a key does to the tree: move focus, open a branch, or close one. */
export type TreeMove = { readonly focus: string } | { readonly open: string } | { readonly close: string } | undefined;

/** The tree pattern's keys: up and down through the visible rows, Home and End, right to open a branch or step into
 * it, left to close it or step out to its parent, and a letter to the next row whose label starts with it. */
export function treeKey(key: string, rows: readonly TreeRow[], at: string, open: ReadonlySet<string>): TreeMove {
  const index = rows.findIndex((row) => row.item.id === at);
  const row = rows[index];
  if (row === undefined) return focus(rows[0]);
  switch (key) {
    case 'ArrowDown':
      return focus(rows[index + 1]);
    case 'ArrowUp':
      return focus(rows[index - 1]);
    case 'Home':
      return focus(rows[0]);
    case 'End':
      return focus(rows.at(-1));
    case 'ArrowRight':
      if (!row.branch) return undefined;
      if (!open.has(row.item.id)) return { open: row.item.id };
      return rows[index + 1]?.parent === row.item.id ? focus(rows[index + 1]) : undefined;
    case 'ArrowLeft':
      if (row.branch && open.has(row.item.id)) return { close: row.item.id };
      return focus(rows.find((candidate) => candidate.item.id === row.parent));
    default:
      return key.length === 1 && key.trim() !== '' ? focus(nextStarting(rows, index, key)) : undefined;
  }
}

function focus(target: TreeRow | undefined): TreeMove {
  return target === undefined ? target : { focus: target.item.id };
}

/** The next row after `index`, wrapping, whose label starts with the letter. */
function nextStarting(rows: readonly TreeRow[], index: number, letter: string): TreeRow | undefined {
  const wanted = letter.toLocaleLowerCase();
  for (let step = 1; step <= rows.length; step += 1) {
    const row = rows[(index + step) % rows.length];
    if (row?.item.label.toLocaleLowerCase().startsWith(wanted) === true) return row;
  }
  return undefined;
}
