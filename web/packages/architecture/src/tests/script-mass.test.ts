/* oxlint-disable prefer-readonly-parameter-types -- Map and Object entries are mutable tuples; they are read here and never written */
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { components } from '../core/script-mass';

/**
 * A `.svelte` file holds the DOM. Past roughly thirty lines of anything that is not props, control
 * construction or a template binding, the logic moves to a control — and this is the count that
 * makes that a fact rather than a good intention.
 *
 * It is a ratchet, in the shape `literals.test.ts` already established: every file above the floor
 * is recorded with the reason it is there, the recorded number must match exactly, and a file not
 * on the list may not cross the floor at all. Paying debt down forces the record to follow it.
 */

const WORKSPACE = fileURLToPath(new URL('../../../../', import.meta.url));
const ROOTS = ['packages/veil-ui/src', 'packages/veil-graph/src'];

/** Where logic stops belonging inline. */
const FLOOR = 30;

/** Files allowed over the floor, each with the reason it is there and its exact count. Empty: none is. */
const DEBT: Readonly<Record<string, { readonly lines: number; readonly why: string }>> = {};

const measured = components(WORKSPACE, ROOTS);

describe('a .svelte file holds the DOM', () => {
  it('measured the components, so a silent pass cannot mean an empty scan', () => {
    expect(measured.size).toBeGreaterThan(20);
  });

  it('keeps inline logic under the floor everywhere the debt is not recorded', () => {
    const over = [...measured]
      .filter(([file, lines]) => lines > FLOOR && DEBT[file] === undefined)
      .map(([file, lines]) => `${file}: ${lines}`)
      .toSorted();
    expect(over, `components over ${FLOOR} lines of inline logic with no recorded reason`).toEqual([]);
  });

  it('never lets recorded debt grow', () => {
    const grown = Object.entries(DEBT)
      .filter(([file, { lines }]) => (measured.get(file) ?? 0) > lines)
      .map(([file, { lines }]) => `${file}: ${measured.get(file) ?? 0} > ${lines}`)
      .toSorted();
    expect(grown, 'components that gained inline logic against their recorded ceiling').toEqual([]);
  });

  it('keeps the record honest — a ceiling may not sit above the debt it records', () => {
    const stale = Object.entries(DEBT)
      .filter(([file, { lines }]) => (measured.get(file) ?? 0) < lines)
      .map(([file, { lines }]) => `${file}: ${measured.get(file) ?? 0} < ${lines}`)
      .toSorted();
    expect(stale, 'debt paid down without the record following it').toEqual([]);
  });

  it('records nothing that no longer exists', () => {
    const gone = Object.keys(DEBT)
      .filter((file) => !measured.has(file))
      .toSorted();
    expect(gone, 'recorded components that are not there any more').toEqual([]);
  });
});
