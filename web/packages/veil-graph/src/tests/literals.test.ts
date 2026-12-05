import { describe, expect, it } from 'vitest';
import { ruleBodies, type Source, sources } from './sources';

const LITERAL = /\d+(?:\.\d+)?(?:px|ms)\b/gu;

interface Found {
  readonly path: string;
  readonly literals: readonly string[];
}

describe('veil-graph holds vars, not values', () => {
  const sheets = sources(['.css']);

  it('reads the graph stylesheets, so a silent pass cannot mean an empty scan', () => {
    expect(sheets.length).toBeGreaterThanOrEqual(5);
  });

  it('writes no raw px or ms outside a breakpoint', () => {
    const offenders = sheets
      .map(({ path, text }: Source): Found => ({ path, literals: ruleBodies(text).match(LITERAL) ?? [] }))
      .filter(({ literals }: Found) => literals.length > 0)
      .map(({ path, literals }: Found) => `${path}: ${literals.join(', ')}`);
    expect(offenders).toEqual([]);
  });
});
