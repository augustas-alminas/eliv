import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { type Collision, readClassCollisions } from '../core/class-ownership';
import { apps } from '../core/surfaces';

/**
 * Every authored class belongs to one stylesheet. The `s-` prefix keeps constructions apart only while no two sheets
 * claim the same name, and nothing else in the gate can see when two do: a new list's global sheet can restyle
 * another view's rows of the same name without a single test failing.
 */

const WORKSPACE = fileURLToPath(new URL('../../../../', import.meta.url));

/** Writes sheets into a temporary root, scans it, and removes it. */
function scan(sheets: Readonly<Record<string, string>>): Collision[] {
  const root = mkdtempSync(join(tmpdir(), 'class-ownership-'));
  try {
    for (const [path, text] of Object.entries(sheets)) {
      mkdirSync(join(root, path, '..'), { recursive: true });
      writeFileSync(join(root, path), text);
    }
    return readClassCollisions(root, [root]);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

describe('the scanner, on sheets it writes itself', () => {
  const found = scan({
    'a/items.css': '.s-item { display: flex; }\n.s-item:hover { color: red; }',
    'b/ItemRow.svelte': '<div class="s-item"></div>\n<style>\n  .s-item { padding: 0; }\n</style>',
    'c/panel.css': '.s-panel .s-note { margin: 0; }\n.s-cell.held { color: blue; }',
    'd/note.css': '.s-note { padding: 1px; }',
    'e/One.svelte': '<style>.s-card { margin: 0; }</style>',
    'f/Two.svelte': '<style>.s-card { padding: 0; }</style>',
    'g/Escape.svelte': '<style>:global(.s-dot) { width: 0; }</style>',
    'h/dot.css': '.s-dot { height: 0; }',
  });

  it('finds a global sheet styling a class another sheet already styles', () => {
    expect(found).toContainEqual({ className: 's-item', sheets: ['a/items.css', 'b/ItemRow.svelte'] });
  });

  it('counts a scoped escape into global scope as global', () => {
    expect(found).toContainEqual({ className: 's-dot', sheets: ['g/Escape.svelte', 'h/dot.css'] });
  });

  it('lets a construction style content it holds, and lets scoped blocks share a name', () => {
    const names = found.map((collision) => collision.className);
    expect(names).not.toContain('s-note');
    expect(names).not.toContain('held');
    expect(names).not.toContain('s-card');
  });
});

describe('the scanner, on selector lists', () => {
  const found = scan({
    'a/wrap.css': [
      '.s-wrap :is(.s-a, .s-tile) { margin: 0; }',
      '.s-wrap :where(.s-b, .s-pane) { margin: 0; }',
      '.s-wrap:not(.s-c, .s-chip) { margin: 0; }',
      '.s-wrap :is(.s-d, :not(.s-e, .s-deep)) { margin: 0; }',
      ".s-attr[data-k='x, .s-quoted'], .s-paren[data-k='('], .s-after { margin: 0; }",
      '.s-list-one, .s-list-two { margin: 0; }',
      '.s-nest:is(:not(.s-f), .s-g) { margin: 0; }',
      ".s-word[data-k~='a'], .s-spaced[aria-label='a b'], .s-nth:nth-child(2n + 1) { margin: 0; }",
    ].join('\n'),
    'b/Held.svelte': [
      '<style>.s-tile {} .s-pane {} .s-chip {} .s-deep {} .s-quoted {} .s-after {} .s-list-two {}',
      '.s-nest {} .s-g {} .s-word {} .s-spaced {} .s-nth {}</style>',
    ].join('\n'),
  });
  const names = found.map((collision) => collision.className);

  it('reads a comma inside :is(), :where() or :not() as part of the selector around it', () => {
    expect(names).not.toContain('s-tile');
    expect(names).not.toContain('s-pane');
    expect(names).not.toContain('s-chip');
    expect(names).not.toContain('s-deep');
  });

  it('reads a comma or a bracket inside a quoted attribute value as part of its selector', () => {
    expect(names).not.toContain('s-quoted');
    expect(found).toContainEqual({ className: 's-after', sheets: ['a/wrap.css', 'b/Held.svelte'] });
  });

  it('splits a selector list at its own commas', () => {
    expect(found).toContainEqual({ className: 's-list-two', sheets: ['a/wrap.css', 'b/Held.svelte'] });
  });

  it('reads a state holding a nested list as part of its class', () => {
    expect(found).toContainEqual({ className: 's-nest', sheets: ['a/wrap.css', 'b/Held.svelte'] });
    expect(names).not.toContain('s-g');
  });

  it('reads a space or a combinator inside an attribute or a state as part of its class', () => {
    for (const className of ['s-word', 's-spaced', 's-nth']) {
      expect(found).toContainEqual({ className, sheets: ['a/wrap.css', 'b/Held.svelte'] });
    }
  });
});

describe('the workspace', () => {
  const dirs = [
    ...apps(WORKSPACE).map((app) => app.src),
    join(WORKSPACE, 'packages/veil-ui/src'),
    join(WORKSPACE, 'packages/veil-graph/src'),
  ];

  it('scans every app and the library, so a silent pass cannot mean an empty scan', () => {
    expect(dirs.length).toBeGreaterThan(1);
  });

  it('gives every class its base rules in one stylesheet', () => {
    const reason = 'classes styled on their own by more than one sheet — give one of them a name of its own';
    expect(readClassCollisions(WORKSPACE, dirs), reason).toEqual([]);
  });
});
