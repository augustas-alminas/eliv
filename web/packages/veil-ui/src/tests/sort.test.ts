import { describe, expect, it } from 'vitest';
import { byText, nextSort, sorted } from '../core/sort/sort';

interface Run {
  readonly name: string;
  readonly time: number;
}

const runs: readonly Run[] = [
  { name: 'run 10', time: 3 },
  { name: 'run 9', time: 1 },
  { name: 'Run 2', time: 3 },
];

const names = (rows: readonly Run[]): string[] => rows.map(({ name }: Run) => name);
const byName = (a: Run, b: Run): number => byText(a.name, b.name);
const byTime = (a: Run, b: Run): number => a.time - b.time;

describe('sorted', () => {
  it('returns the rows untouched when nothing sorts them', () => {
    expect(sorted(runs, null, byName)).toBe(runs);
  });

  it('orders names by reading order, numbers by value', () => {
    expect(names(sorted(runs, { key: 'name', direction: 'ascending' }, byName))).toEqual(['Run 2', 'run 9', 'run 10']);
  });

  it('keeps equal rows in their original order either way', () => {
    expect(names(sorted(runs, { key: 'time', direction: 'descending' }, byTime))).toEqual(['run 10', 'Run 2', 'run 9']);
  });

  it('never moves the caller array', () => {
    const before = names(runs);
    sorted(runs, { key: 'name', direction: 'descending' }, byName);
    expect(names(runs)).toEqual(before);
  });
});

describe('nextSort', () => {
  it('starts a new column ascending and flips the same column', () => {
    expect(nextSort(null, 'name')).toEqual({ key: 'name', direction: 'ascending' });
    expect(nextSort({ key: 'name', direction: 'ascending' }, 'name')).toEqual({ key: 'name', direction: 'descending' });
    expect(nextSort({ key: 'name', direction: 'descending' }, 'time')).toEqual({ key: 'time', direction: 'ascending' });
  });
});
