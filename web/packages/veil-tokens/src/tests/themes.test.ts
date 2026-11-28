import { describe, expect, it } from 'vitest';
import { readSheet } from './sheet';

/* CSS cannot share one block between a media query and an attribute selector, so the dark palette is written twice:
   once for the system's setting, once for an explicit choice. Two copies drift; this holds them to one. */

const sheet = readSheet();
/** A length in px as a number: '44px' is 44. */
const px = (value: string): number => Number(value.replace(/px$/u, ''));

const colour = (name: string): boolean => !name.startsWith('--vl-z-') && !/^--vl-(?:space|text|leading)/u.test(name);

describe('the dark palette', () => {
  it('is the same block whether the system or the reader chose it', () => {
    expect([...sheet.darkByChoice]).toEqual([...sheet.darkBySystem]);
  });

  it('redefines only roles the light palette defines', () => {
    const strays = [...sheet.darkBySystem.keys()].filter((name) => !sheet.light.has(name));
    expect(strays).toEqual([]);
  });

  it('gives every light colour role a dark value, so no role shows its light colour on a dark ground', () => {
    const lightColours = [...sheet.light.keys()].filter(
      (name) => colour(name) && /#|rgba?\(/u.test(sheet.light.get(name) ?? ''),
    );
    const missing = lightColours.filter((name) => !sheet.darkBySystem.has(name));
    expect(missing).toEqual([]);
  });
});

describe('touch sizes', () => {
  it('only resize what the pointer-sized sheet already defines', () => {
    const strays = [...sheet.coarse.keys()].filter((name) => !sheet.light.has(name));
    expect(strays).toEqual([]);
  });

  it('never shrink a control under the finger', () => {
    for (const name of ['--vl-control-h', '--vl-control-h-sm', '--vl-table-row', '--vl-nav-item', '--vl-tab-h']) {
      const touch = px(sheet.coarse.get(name) ?? '0');
      expect(touch, `${name} under a coarse pointer`).toBeGreaterThanOrEqual(36);
      expect(touch).toBeGreaterThan(px(sheet.light.get(name) ?? '0'));
    }
  });
});

describe('the square law', () => {
  it('rounds no corner past 4px: the system is square', () => {
    const radii = [...sheet.light.keys()].filter((name) => name.startsWith('--vl-radius'));
    expect(radii.length).toBeGreaterThan(2);
    for (const name of radii) expect(px(sheet.light.get(name) ?? ''), name).toBeLessThanOrEqual(4);
  });
});
