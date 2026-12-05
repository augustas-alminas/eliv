/** Bounded immutable undo/redo stack for any serializable graph state. */
export class GraphHistory<T> {
  readonly #limit: number;
  #past: T[] = [];
  #future: T[] = [];

  constructor(limit = 50) {
    this.#limit = Math.max(1, limit);
  }

  get canUndo(): boolean {
    return this.#past.length > 0;
  }

  get canRedo(): boolean {
    return this.#future.length > 0;
  }

  push(snapshot: T): void {
    this.#past.push(snapshot);
    if (this.#past.length > this.#limit) this.#past.shift();
    this.#future = [];
  }

  undo(current: T): T | null {
    const prev = this.#past.pop();
    if (prev === undefined) return null;
    this.#future.push(current);
    return prev;
  }

  redo(current: T): T | null {
    const next = this.#future.pop();
    if (next === undefined) return null;
    this.#past.push(current);
    return next;
  }

  clear(): void {
    this.#past = [];
    this.#future = [];
  }
}
