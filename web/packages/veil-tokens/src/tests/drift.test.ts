import { describe, expect, it } from 'vitest';
import { roleLines } from '../../../../spec/tools/scales';
import { readSheet } from './sheet';

/* The colour roles are steps of the scales in spec/tools/scales.ts, which writes tokens.css's colour blocks. A
   value edited by hand here drifts from its scale, so a hand edit fails until the generator is changed instead. */

const sheet = readSheet();

function generated(theme: 'light' | 'dark'): Map<string, string> {
  const found = new Map<string, string>();
  for (const line of roleLines(theme)) {
    const match = /^(--vl-[\w-]+): (.+);$/u.exec(line);
    if (match?.[1] !== undefined && match[2] !== undefined) found.set(match[1], match[2]);
  }
  return found;
}

describe('the colour roles match their scales', () => {
  it.each(['light', 'dark'] as const)('in the %s theme', (theme) => {
    const block = theme === 'light' ? sheet.light : sheet.darkBySystem;
    const roles = generated(theme);
    expect(roles.size).toBeGreaterThan(40);
    const differing = [...roles.keys()]
      .filter((name) => block.get(name) !== roles.get(name))
      .map(
        (name) => `${name}: tokens.css has ${block.get(name) ?? 'nothing'}, the scale gives ${roles.get(name) ?? ''}`,
      );
    expect(differing).toEqual([]);
  });
});
