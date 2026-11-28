/* oxlint-disable prefer-readonly-parameter-types -- the palette reads key events and drives its live dialog */
import { tick } from 'svelte';
import type { IconName } from '../icon';

export interface PaletteCommand {
  readonly id: string;
  /** The act, as its button would name it: "Start session". */
  readonly label: string;
  /** The heading it is listed under: "Sessions". Commands keep the order their groups first appear in. */
  readonly group?: string;
  readonly icon?: IconName;
  /** Its own key, as caps: ['G', 'R']. Shown, never bound here. */
  readonly keys?: readonly string[];
  /** Other words it is found by: "launch" for "Start session". */
  readonly words?: readonly string[];
  /** Hidden while the query is empty so large dynamic sets stay scannable until the user types. */
  readonly searchOnly?: boolean;
  readonly act: () => void;
}

export interface PaletteEntry {
  readonly command: PaletteCommand;
  /** Its place in the whole list, which is what the active index counts. */
  readonly index: number;
}

export interface PaletteGroup {
  readonly label: string | undefined;
  readonly entries: readonly PaletteEntry[];
}

/** How closely a command matches the query's terms: 0 when its name starts with the query, 1 when a word of its name
 * starts with the first term, 2 when every term is only somewhere in its words; null when a term is missing. */
function closeness(command: PaletteCommand, terms: readonly string[]): number | null {
  const label = command.label.toLowerCase();
  const haystack = [label, ...(command.words ?? []), command.group ?? ''].join(' ').toLowerCase();
  if (!terms.every((term) => haystack.includes(term))) return null;
  if (label.startsWith(terms.join(' '))) return 0;
  const [first = ''] = terms;
  return label.split(/\s+/u).some((word) => word.startsWith(first)) ? 1 : 2;
}

/** A command palette's behaviour: the commands the query matches, grouped, the closest first within each group; the
 * active one, moved by the arrow keys with focus kept in the field; Enter runs it. */
export class PaletteControl {
  query = $state('');
  active = $state(0);
  dialog: HTMLDialogElement | undefined;
  list: HTMLElement | undefined;
  readonly #commands: () => readonly PaletteCommand[];

  readonly groups: readonly PaletteGroup[] = $derived.by(() => {
    const terms = this.query.toLowerCase().split(/\s+/u).filter(Boolean);
    const buckets = new Map<string | undefined, { command: PaletteCommand; closeness: number }[]>();
    for (const command of this.#commands()) {
      if (terms.length === 0 && command.searchOnly === true) continue;
      const score = closeness(command, terms);
      if (score === null) continue;
      const bucket = buckets.get(command.group) ?? [];
      bucket.push({ command, closeness: score });
      buckets.set(command.group, bucket);
    }
    let index = 0;
    return [...buckets].map(([label, bucket]) => ({
      label,
      entries: bucket
        .toSorted((a, b) => a.closeness - b.closeness)
        .map(({ command }) => {
          index += 1;
          return { command, index: index - 1 };
        }),
    }));
  });

  readonly matches: readonly PaletteCommand[] = $derived(
    this.groups.flatMap((group) => group.entries.map((entry) => entry.command)),
  );

  constructor(commands: () => readonly PaletteCommand[]) {
    this.#commands = commands;
  }

  get current(): PaletteCommand | undefined {
    return this.matches[this.active];
  }

  /** What a screen reader hears as the list changes. */
  get summary(): string {
    const count = this.matches.length;
    if (count === 0) return `No commands match “${this.query.trim()}”`;
    return `${count} ${count === 1 ? 'command' : 'commands'}`;
  }

  search(query: string): void {
    this.query = query;
    this.active = 0;
  }

  /** Moves the active command, wrapping at either end, and brings it into view. */
  move(by: number): void {
    const count = this.matches.length;
    if (count === 0) return;
    this.active = (((this.active + by) % count) + count) % count;
    void tick().then(() => {
      this.list?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' });
    });
  }

  /** Closes the palette first, so focus is back where it was before the command acts on it. */
  run(command: PaletteCommand): void {
    this.dialog?.close();
    command.act();
  }

  onkeydown = (event: Pick<KeyboardEvent, 'key' | 'preventDefault'>): void => {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      this.move(event.key === 'ArrowDown' ? 1 : -1);
    } else if (event.key === 'Enter' && this.current !== undefined) {
      event.preventDefault();
      this.run(this.current);
    }
  };

  /** Ctrl K or ⌘ K, by the key's place as well as its letter, so a Cyrillic or Greek layout opens it too. A held key's
   * repeats are ignored, so holding it does not flicker the palette. */
  static isShortcut(
    event: Pick<KeyboardEvent, 'key' | 'code' | 'repeat' | 'ctrlKey' | 'metaKey' | 'altKey' | 'shiftKey'>,
  ): boolean {
    const chord = (event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey && !event.repeat;
    return chord && (event.code === 'KeyK' || event.key.toLowerCase() === 'k');
  }
}
