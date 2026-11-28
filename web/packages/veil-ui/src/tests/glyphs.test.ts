import { describe, expect, it } from 'vitest';
import { GLYPHS, type Shape } from '../components/icon/glyphs';
import { pathPoints } from './path-walk';

/* Every glyph is drawn inside its 24-unit square with room left for the stroke: a point closer to the edge than half
   the stroke's width is clipped by the viewBox. Paths are walked command by command, relative ones included. */

const STROKE = 1.6;
const HEAVY = 3.2;

interface Bounds {
  readonly min: number;
  readonly max: number;
}

/** The extent a shape's outline reaches, before its stroke. */
function bounds(shape: Shape): Bounds {
  if ('path' in shape) {
    const values = pathPoints(shape.path).flat();
    return { min: Math.min(...values), max: Math.max(...values) };
  }
  if ('circle' in shape) {
    const [cx, cy, r] = shape.circle;
    return { min: Math.min(cx, cy) - r, max: Math.max(cx, cy) + r };
  }
  if ('rect' in shape) {
    const [x, y, width, height] = shape.rect;
    return { min: Math.min(x, y), max: Math.max(x + width, y + height) };
  }
  const [cx, cy, rx, ry] = shape.ellipse;
  return { min: Math.min(cx - rx, cy - ry), max: Math.max(cx + rx, cy + ry) };
}

describe('the icon set', () => {
  it('walks paths faithfully', () => {
    expect(pathPoints('M9 6l6 6-6 6')).toEqual([
      [9, 6],
      [15, 12],
      [9, 18],
    ]);
    const half = pathPoints('M4 12a8 8 0 0 0 16 0').flat();
    expect(Math.max(...half)).toBeCloseTo(20, 5);
    expect(Math.min(...half)).toBeCloseTo(4, 5);
    expect(pathPoints('M4 4h6v6H4Z')).toEqual([
      [4, 4],
      [10, 4],
      [10, 10],
      [4, 10],
    ]);
  });

  it('draws every glyph inside its square with room for the stroke', () => {
    const clipped = Object.entries(GLYPHS).flatMap(([name, shapes]: readonly [string, readonly Shape[]]) =>
      shapes.flatMap((shape: Shape) => {
        const inset = ('heavy' in shape ? HEAVY : STROKE) / 2;
        const { min, max } = bounds(shape);
        return min < inset || max > 24 - inset ? [`${name}: ${min.toFixed(2)}..${max.toFixed(2)}`] : [];
      }),
    );
    expect(clipped).toEqual([]);
  });
});
