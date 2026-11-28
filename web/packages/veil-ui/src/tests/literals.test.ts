import { describe, expect, it } from 'vitest';
import { ruleBodies, type Source, sources } from './sources';

/* veil-ui holds no values, only var(). A length or a duration written into a component is a value that has escaped the
   system, and the next surface that needs it will guess a different one. */

const LITERAL = /\d+(?:\.\d+)?(?:px|ms)\b/gu;

interface Found {
  readonly path: string;
  readonly literals: readonly string[];
}

describe('veil-ui holds vars, not values', () => {
  const sheets = sources(['.css']);

  it('reads the library, so a silent pass cannot mean an empty scan', () => {
    expect(sheets.length).toBeGreaterThan(40);
  });

  it('writes no raw px or ms outside a breakpoint', () => {
    const offenders = sheets
      .map(({ path, text }: Source): Found => ({ path, literals: ruleBodies(text).match(LITERAL) ?? [] }))
      .filter(({ literals }: Found) => literals.length > 0)
      .map(({ path, literals }: Found) => `${path}: ${literals.join(', ')}`);
    expect(offenders).toEqual([]);
  });
});
