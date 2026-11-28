import { SvelteSet } from 'svelte/reactivity';

/** Which rows of a table are chosen for a bulk act, by key. The head's checkbox reads `all` and `some`. */
export class TableSelection {
  readonly chosen = new SvelteSet<string>();

  has(key: string): boolean {
    return this.chosen.has(key);
  }

  toggle(key: string): void {
    if (this.chosen.has(key)) this.chosen.delete(key);
    else this.chosen.add(key);
  }

  /** Every shown row chosen, or none: what the head's checkbox does. */
  toggleAll(keys: readonly string[]): void {
    if (this.all(keys)) for (const key of keys) this.chosen.delete(key);
    else for (const key of keys) this.chosen.add(key);
  }

  clear(): void {
    this.chosen.clear();
  }

  all(keys: readonly string[]): boolean {
    return keys.length > 0 && keys.every((key) => this.chosen.has(key));
  }

  some(keys: readonly string[]): boolean {
    return keys.some((key) => this.chosen.has(key)) && !this.all(keys);
  }

  get size(): number {
    return this.chosen.size;
  }
}
