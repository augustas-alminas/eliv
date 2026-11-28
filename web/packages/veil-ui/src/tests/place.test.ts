import { describe, expect, it } from 'vitest';
import { place, type PlaceOptions } from '../core/anchor/place';

const VIEW = { width: 1000, height: 800 };
const SIZE = { width: 200, height: 40 };
const TIP: PlaceOptions = { side: 'above', align: 'center', gap: 8, margin: 8 };
const CARD: PlaceOptions = { side: 'below', align: 'start', gap: 4, margin: 8 };
const anchor = (top: number, left: number): { top: number; left: number; width: number; height: number } => ({
  top,
  left,
  width: 32,
  height: 32,
});

describe('place', () => {
  it('sits on the preferred side, centred or at the start, a gap away', () => {
    expect(place(anchor(400, 400), SIZE, VIEW, TIP)).toEqual({ top: 352, left: 316, side: 'above' });
    expect(place(anchor(400, 400), SIZE, VIEW, CARD)).toEqual({ top: 436, left: 400, side: 'below' });
    expect(place(anchor(400, 400), SIZE, VIEW, { ...CARD, align: 'end' }).left).toBe(232);
  });

  it('flips when the preferred side runs out of window', () => {
    expect(place(anchor(20, 400), SIZE, VIEW, TIP)).toEqual({ top: 60, left: 316, side: 'below' });
    expect(place(anchor(750, 400), SIZE, VIEW, CARD)).toEqual({ top: 706, left: 400, side: 'above' });
  });

  it('keeps inside the window sideways, a margin from each edge', () => {
    expect(place(anchor(400, 0), SIZE, VIEW, TIP).left).toBe(8);
    expect(place(anchor(400, 980), SIZE, VIEW, TIP).left).toBe(792);
  });

  it('takes the roomier side when neither fits, and starts at the margin when taller than the window', () => {
    const tall = { width: 200, height: 500 };
    expect(place(anchor(300, 400), tall, VIEW, CARD)).toEqual({ top: 292, left: 400, side: 'below' });
    expect(place(anchor(400, 400), { width: 200, height: 900 }, VIEW, CARD).top).toBe(8);
  });

  it('places to the right or left, flips at the window edge, and clamps vertically', () => {
    const rightOpts: PlaceOptions = { side: 'right', align: 'start', gap: 8, margin: 8 };
    expect(place(anchor(100, 200), SIZE, VIEW, rightOpts)).toEqual({ top: 100, left: 240, side: 'right' });
    expect(place(anchor(100, 900), SIZE, VIEW, rightOpts)).toEqual({ top: 100, left: 692, side: 'left' });
    expect(place(anchor(780, 200), { width: 200, height: 120 }, VIEW, rightOpts)).toEqual({
      top: 672,
      left: 240,
      side: 'right',
    });
  });
});
