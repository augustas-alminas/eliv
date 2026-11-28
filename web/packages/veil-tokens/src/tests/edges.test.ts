import { describe, expect, it } from 'vitest';
import { MARKS, ratio } from './law';
import { readSheet } from './sheet';

/* APCA judges text. What is not text — the edge that says where a field is, the box of a checkbox, the track of a
   switch, the focus ring, a status dot — is held to WCAG 2.2's non-text contrast instead: 3:1 against what it sits
   on (success criterion 1.4.11). */

const sheet = readSheet();

describe('the contrast ratio, as this test computes it', () => {
  it('matches the reference extremes', () => {
    expect(ratio('#000000', '#ffffff')).toBeCloseTo(21, 5);
    expect(ratio('#777777', '#ffffff')).toBeCloseTo(4.48, 2);
  });
});

const dark = new Map([...sheet.light, ...sheet.darkBySystem]);

describe.each(['light', 'dark'] as const)('the %s theme', (theme) => {
  const tokens = theme === 'light' ? sheet.light : dark;
  it.each(MARKS)('sets %s against %s at 3:1 or more', (mark, on) => {
    const one = tokens.get(`--vl-${mark}`);
    const other = tokens.get(`--vl-${on}`);
    if (one === undefined || other === undefined) throw new Error(`no --vl-${one === undefined ? mark : on}`);
    expect(ratio(one, other)).toBeGreaterThanOrEqual(3);
  });
});

describe('a field', () => {
  it('carries its 3:1 edge on its foot, the control edge the marks above hold, with a pale frame beside it', () => {
    expect(sheet.light.get('--vl-field-foot')).toBe('var(--vl-line-control)');
    expect(sheet.light.get('--vl-field-edge')).toBe('var(--vl-line-strong)');
  });

  it('draws focus as an accent foot inside its own box, never a glow outside it, invalid or not', () => {
    expect(sheet.light.get('--vl-ring-field')).toMatch(/^inset [^,]+ var\(--vl-accent-edge\)$/u);
    expect(sheet.light.has('--vl-ring-field-fail')).toBe(false);
  });
});
