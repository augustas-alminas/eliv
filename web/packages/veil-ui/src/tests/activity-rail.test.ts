import { describe, expect, it } from 'vitest';
import { clampPaneWidth, nextActivitySelection } from '../components/activity-rail';

describe('clampPaneWidth', () => {
  it('clamps and rounds within min and max bounds', () => {
    expect(clampPaneWidth(120, 200, 440)).toBe(200);
    expect(clampPaneWidth(285.6, 200, 440)).toBe(286);
    expect(clampPaneWidth(600, 200, 440)).toBe(440);
    expect(clampPaneWidth(Number.NaN, 200, 440)).toBe(200);
  });
});

describe('nextActivitySelection', () => {
  it('toggles off when clicking the active tab and switches otherwise', () => {
    expect(nextActivitySelection(null, 'templates')).toBe('templates');
    expect(nextActivitySelection('templates', 'templates')).toBeNull();
    expect(nextActivitySelection('templates', 'nodes')).toBe('nodes');
  });
});
