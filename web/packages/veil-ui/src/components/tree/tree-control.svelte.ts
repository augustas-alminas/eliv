/* oxlint-disable prefer-readonly-parameter-types -- the tree reads key events and focuses its own rows */
import { tick, untrack } from 'svelte';
import { treeKey, visibleRows, type TreeItem, type TreeRow } from './tree';

/** What the tree reads from its owner and writes back. */
export interface TreeBinding {
  readonly items: () => readonly TreeItem[];
  readonly open: () => readonly string[];
  readonly setOpen: (open: readonly string[]) => void;
  readonly selected: () => string | undefined;
  readonly choose: (id: string) => void;
}

/** A tree's behaviour: the visible rows, the one row that takes Tab, branches opened and closed, focus moved by the
 * pattern's keys without choosing, and Enter, Space or a click to choose. */
export class TreeControl {
  focused = $state<string>();
  root: HTMLElement | undefined;
  readonly #bound: TreeBinding;
  /** Whether focus is in the tree, so a row vanishing under it hands focus on rather than dropping it. */
  #inside = false;
  /** Each shown row's parent, as the rows last stood, to find where a vanished row's focus goes. */
  #parents = new Map<string, string | undefined>();

  readonly openSet: ReadonlySet<string> = $derived.by(() => new Set(this.#bound.open()));
  readonly rows: readonly TreeRow[] = $derived.by(() => visibleRows(this.#bound.items(), this.openSet));
  /** The last focused row if it is still shown, else the chosen one, else the first. */
  readonly current: string | undefined = $derived.by(() => {
    const shown = (id: string | undefined): string | undefined => this.rows.find((row) => row.item.id === id)?.item.id;
    return shown(this.focused) ?? shown(this.#bound.selected()) ?? this.rows[0]?.item.id;
  });

  constructor(bound: TreeBinding) {
    this.#bound = bound;
    $effect(() => {
      this.#keep(this.rows);
    });
  }

  toggle(id: string): void {
    const open = this.#bound.open();
    this.#bound.setOpen(this.openSet.has(id) ? open.filter((each) => each !== id) : [...open, id]);
  }

  enter(): void {
    this.#inside = true;
  }

  /** Focus leaving for another place gives up the tree's claim; a focused row removed under it does not. */
  leave(event: FocusEvent): void {
    const to = event.relatedTarget;
    if (to instanceof Node && this.root?.contains(to) === true) return;
    const from = event.target;
    queueMicrotask(() => {
      this.#inside = from instanceof Node && !from.isConnected;
    });
  }

  /** When the focused row leaves the shown rows, by a branch closed from outside or items that changed, focus moves to
   * its nearest ancestor still shown, else to the row that takes Tab. */
  #keep(rows: readonly TreeRow[]): void {
    const shown = new Set(rows.map((row) => row.item.id));
    const focused = untrack(() => this.focused);
    if (focused !== undefined && !shown.has(focused)) {
      let at = this.#parents.get(focused);
      while (at !== undefined && !shown.has(at)) at = this.#parents.get(at);
      this.focused = at;
      const held = document.activeElement;
      if (this.#inside && (held === null || held === document.body)) void this.#moveTo(untrack(() => this.current));
    }
    this.#parents = new Map(rows.map((row) => [row.item.id, row.parent]));
  }

  choose(row: TreeRow): void {
    this.focused = row.item.id;
    if (row.branch) this.toggle(row.item.id);
    this.#bound.choose(row.item.id);
  }

  onKey(event: KeyboardEvent, row: TreeRow): void {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      this.choose(row);
      return;
    }
    const move = treeKey(event.key, this.rows, row.item.id, this.openSet);
    if (move === undefined) return;
    event.preventDefault();
    if ('focus' in move) void this.#moveTo(move.focus);
    else this.toggle('open' in move ? move.open : move.close);
  }

  async #moveTo(id: string | undefined): Promise<void> {
    if (id === undefined) return;
    this.focused = id;
    await tick();
    this.root?.querySelector<HTMLElement>(`[data-id="${CSS.escape(id)}"]`)?.focus();
  }
}
