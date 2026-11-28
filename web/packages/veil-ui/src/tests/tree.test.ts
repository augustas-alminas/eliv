import { describe, expect, it } from 'vitest';
import { treeKey, visibleRows, type TreeItem } from '../components/tree/tree';

const ITEMS: readonly TreeItem[] = [
  {
    id: 'app',
    label: 'app',
    children: [
      { id: 'app/core', label: 'core', children: [{ id: 'app/core/router.ts', label: 'router.ts' }] },
      { id: 'app/main', label: 'main.ts' },
    ],
  },
  { id: 'migrations', label: 'migrations', children: [] },
  { id: 'readme', label: 'README.md' },
];

const ids = (open: readonly string[]): string[] => visibleRows(ITEMS, new Set(open)).map((row) => row.item.id);

describe('visibleRows', () => {
  it('shows the roots, and the children of open branches only', () => {
    expect(ids([])).toEqual(['app', 'migrations', 'readme']);
    expect(ids(['app'])).toEqual(['app', 'app/core', 'app/main', 'migrations', 'readme']);
    expect(ids(['app/core'])).toEqual(['app', 'migrations', 'readme']);
    expect(ids(['app', 'app/core'])).toEqual([
      'app',
      'app/core',
      'app/core/router.ts',
      'app/main',
      'migrations',
      'readme',
    ]);
  });

  it('tells each row its level, its place among its siblings, and whether it is a branch', () => {
    const core = visibleRows(ITEMS, new Set(['app'])).find((row) => row.item.id === 'app/core');
    expect(core).toMatchObject({ level: 2, setSize: 2, position: 1, parent: 'app', branch: true });
    const empty = visibleRows(ITEMS, new Set()).find((row) => row.item.id === 'migrations');
    expect(empty?.branch).toBe(true);
  });
});

describe('treeKey', () => {
  const open = new Set(['app']);
  const rows = visibleRows(ITEMS, open);
  const key = (name: string, at: string): ReturnType<typeof treeKey> => treeKey(name, rows, at, open);

  it('moves through the visible rows, stopping at either end', () => {
    expect(key('ArrowDown', 'app')).toEqual({ focus: 'app/core' });
    expect(key('ArrowUp', 'app/core')).toEqual({ focus: 'app' });
    expect(key('ArrowUp', 'app')).toBeUndefined();
    expect(key('ArrowDown', 'readme')).toBeUndefined();
    expect(key('Home', 'readme')).toEqual({ focus: 'app' });
    expect(key('End', 'app')).toEqual({ focus: 'readme' });
  });

  it('opens a closed branch to the right, then steps into it', () => {
    expect(key('ArrowRight', 'app/core')).toEqual({ open: 'app/core' });
    expect(key('ArrowRight', 'app')).toEqual({ focus: 'app/core' });
    expect(key('ArrowRight', 'migrations')).toEqual({ open: 'migrations' });
    expect(key('ArrowRight', 'readme')).toBeUndefined();
  });

  it('steps into nothing when an open branch is empty', () => {
    const withEmpty = new Set(['migrations']);
    expect(treeKey('ArrowRight', visibleRows(ITEMS, withEmpty), 'migrations', withEmpty)).toBeUndefined();
  });

  it('closes an open branch to the left, and otherwise steps out to the parent', () => {
    expect(key('ArrowLeft', 'app')).toEqual({ close: 'app' });
    expect(key('ArrowLeft', 'app/main')).toEqual({ focus: 'app' });
    expect(key('ArrowLeft', 'readme')).toBeUndefined();
  });

  it('jumps to the next row starting with a typed letter, wrapping', () => {
    expect(key('m', 'app')).toEqual({ focus: 'app/main' });
    expect(key('m', 'app/main')).toEqual({ focus: 'migrations' });
    expect(key('A', 'readme')).toEqual({ focus: 'app' });
    expect(key('z', 'app')).toBeUndefined();
    expect(key(' ', 'app')).toBeUndefined();
  });

  it('starts at the first row when the focused one is gone', () => {
    expect(key('ArrowDown', 'missing')).toEqual({ focus: 'app' });
  });
});
