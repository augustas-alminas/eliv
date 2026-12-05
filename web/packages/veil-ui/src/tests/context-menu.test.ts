import { describe, expect, it } from 'vitest';
import type { MenuEntry } from '../components/menu/entry';
import { normalizeMenuEntries, placeContextMenu } from '../components/context-menu';

const item = (label: string): MenuEntry => ({ label, act: () => {} });

describe('normalizeMenuEntries', () => {
  it('strips leading, trailing, and consecutive separators', () => {
    const out = normalizeMenuEntries([
      'separator',
      item('Copy'),
      'separator',
      'separator',
      item('Delete'),
      'separator',
    ]);
    expect(out.map((entry) => (entry === 'separator' ? '---' : entry.label))).toEqual(['Copy', '---', 'Delete']);
  });

  it('returns empty for separator-only lists', () => {
    expect(normalizeMenuEntries(['separator', 'separator'])).toEqual([]);
  });
});

describe('placeContextMenu', () => {
  it('opens at the pointer when space permits', () => {
    const spot = placeContextMenu({ x: 120, y: 140 }, { width: 220, height: 180 }, { width: 1280, height: 800 }, 8);
    expect(spot).toEqual({ left: 120, top: 140 });
  });

  it('flips and clamps inside the viewport near bottom-right edges', () => {
    const spot = placeContextMenu({ x: 1240, y: 760 }, { width: 220, height: 180 }, { width: 1280, height: 800 }, 8);
    expect(spot.left).toBeLessThanOrEqual(1280 - 220 - 8);
    expect(spot.top).toBeLessThanOrEqual(760 - 180);
    expect(spot.left).toBeGreaterThanOrEqual(8);
    expect(spot.top).toBeGreaterThanOrEqual(8);
  });
});
