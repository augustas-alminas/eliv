import { relative } from 'node:path';
import { sheetsIn } from './sheets';

/**
 * Reads which stylesheets give a class its base rules. A stylesheet outside a component has no scope, so a class
 * name is the only thing keeping two constructions apart: two sheets each styling `.s-x` on its own are two
 * constructions writing over each other, decided by whichever sheet loads last.
 *
 * A base rule is a selector that is one class and nothing around it — states, attributes and pseudo-elements on
 * that same class included. Anything anchored by an ancestor (`.s-item .s-markdown`) or by a second class on the
 * same element (`.s-cell.held`) is a construction reaching into content it holds, which the architecture sanctions.
 * A scoped `<style>` block cannot collide with another scoped block, but a global sheet reaches into it.
 */

export interface Collision {
  readonly className: string;
  /** The sheets giving it base rules, relative to the scanned root, sorted. */
  readonly sheets: readonly string[];
}

/**
 * Where a selector text's own characters are: the brackets and parentheses themselves, but nothing they hold, no quoted
 * value and no escaped character. A comma, a space or a class inside `:is()`, `:not()` or an attribute selector, at any
 * depth, belongs to the selector around it.
 */
function* ownIndices(text: string): Generator<number> {
  let depth = 0;
  let quote = '';
  for (let i = 0; i < text.length; i += 1) {
    const char = text[i];
    if (char === '\\') i += 1;
    else if (quote !== '') {
      if (char === quote) quote = '';
    } else if (char === '"' || char === "'") quote = char;
    else if (char === '(' || char === '[') {
      if (depth === 0) yield i;
      depth += 1;
    } else if (char === ')' || char === ']') {
      depth -= 1;
      if (depth === 0) yield i;
    } else if (depth === 0) yield i;
  }
}

/** A selector list's selectors, split at its own commas only. */
function selectorsOf(list: string): string[] {
  const selectors: string[] = [];
  let start = 0;
  for (const i of ownIndices(list)) {
    if (list[i] !== ',') continue;
    selectors.push(list.slice(start, i));
    start = i + 1;
  }
  selectors.push(list.slice(start));
  return selectors;
}

/** The one class a selector gives base rules to, or null when the selector is anchored or not a class at all. */
function baseClass(selector: string): string | null {
  const escaped = /^:global\((.*)\)$/u.exec(selector)?.[1] ?? selector;
  if (!escaped.startsWith('.')) return null;
  const compound = [...ownIndices(escaped)].map((i) => escaped[i]).join('');
  if (/[\s>+~]/u.test(compound)) return null;
  const classes: string[] = [];
  for (const [, name = ''] of compound.matchAll(/\.([a-zA-Z][\w-]*)/gu)) classes.push(name);
  return classes.length === 1 ? (classes[0] ?? null) : null;
}

/** Classes given base rules in more than one sheet, where at least one of those sheets is global. */
export function readClassCollisions(root: string, dirs: readonly string[]): Collision[] {
  const owners = new Map<string, Map<string, boolean>>();
  for (const sheet of dirs.flatMap((dir) => sheetsIn(dir))) {
    const css = sheet.css.replaceAll(/\/\*[\s\S]*?\*\//gu, '');
    for (const [, selectors = ''] of css.matchAll(/([^{}@;]+)\{/gu)) {
      for (const selector of selectorsOf(selectors)) {
        const className = baseClass(selector.trim());
        if (className === null) continue;
        const sheets = owners.get(className) ?? new Map<string, boolean>();
        const where = relative(root, sheet.path).replaceAll('\\', '/');
        sheets.set(where, (sheets.get(where) ?? false) || sheet.global || selector.trim().startsWith(':global('));
        owners.set(className, sheets);
      }
    }
  }
  const collisions: Collision[] = [];
  for (const [className, sheets] of owners) {
    if (sheets.size > 1 && [...sheets.values()].includes(true)) {
      collisions.push({ className, sheets: [...sheets.keys()].toSorted() });
    }
  }
  return collisions.toSorted((a, b) => a.className.localeCompare(b.className));
}
