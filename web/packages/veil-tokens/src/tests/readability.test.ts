import { describe, expect, it } from 'vitest';
import { contrast, readingsIn } from './law';
import { readSheet } from './sheet';

/* The repository's readability law, applied to Veil: APCA from the tokens, in both themes. Primary reading
   text reaches Lc 90, secondary text 75, meta text and labels 60 (50 at night), a disabled label 30. */

const sheet = readSheet();

describe('APCA, as this test computes it', () => {
  it('matches the published reference readings, so the instrument is proven before it judges', () => {
    expect(contrast('#888888', '#ffffff')).toBeCloseTo(63.06, 2);
    expect(contrast('#ffffff', '#888888')).toBeCloseTo(-68.54, 2);
    expect(contrast('#000000', '#ffffff')).toBeCloseTo(106.04, 2);
    expect(contrast('#ffffff', '#000000')).toBeCloseTo(-107.88, 2);
  });
});

const dark = new Map([...sheet.light, ...sheet.darkBySystem]);

describe.each(['light', 'dark'] as const)('the %s theme', (theme) => {
  const tokens = theme === 'light' ? sheet.light : dark;
  it.each(readingsIn(theme))('sets $ink on $on at Lc $floor or above', ({ ink, on, floor }) => {
    const text = tokens.get(`--vl-${ink}`);
    const ground = tokens.get(`--vl-${on}`);
    if (text === undefined || ground === undefined) throw new Error(`no --vl-${text === undefined ? ink : on}`);
    expect(Math.abs(contrast(text, ground))).toBeGreaterThanOrEqual(floor);
  });
});
