/** A JSON value as the tree shows it: a leaf with its text and kind, or a branch with its entries and a count. */
export type JsonNode =
  | { readonly kind: 'leaf'; readonly type: 'string' | 'number' | 'boolean' | 'null'; readonly text: string }
  | {
      readonly kind: 'branch';
      readonly type: 'object' | 'array';
      readonly entries: readonly (readonly [key: string, value: unknown])[];
      readonly summary: string;
    };

const plural = (count: number, one: string, many: string): string => `${String(count)} ${count === 1 ? one : many}`;

/** How one value reads in the tree. A string keeps its quotes, so "1" and 1 never look alike. */
export function readNode(value: unknown): JsonNode {
  if (value === null) return { kind: 'leaf', type: 'null', text: 'null' };
  if (Array.isArray(value)) {
    const entries = value.map((item: unknown, index): readonly [string, unknown] => [String(index), item]);
    return { kind: 'branch', type: 'array', entries, summary: plural(entries.length, 'item', 'items') };
  }
  if (typeof value === 'object') {
    const entries = Object.entries(value);
    return { kind: 'branch', type: 'object', entries, summary: plural(entries.length, 'key', 'keys') };
  }
  if (typeof value === 'string') return { kind: 'leaf', type: 'string', text: JSON.stringify(value) };
  if (typeof value === 'number') return { kind: 'leaf', type: 'number', text: String(value) };
  if (typeof value === 'boolean') return { kind: 'leaf', type: 'boolean', text: String(value) };
  // Not JSON (undefined, a function, a symbol): shown by its kind, as JSON.stringify would drop it.
  return { kind: 'leaf', type: 'null', text: typeof value };
}
