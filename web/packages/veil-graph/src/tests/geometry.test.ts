import { describe, expect, it } from 'vitest';
import {
  clampZoom,
  cubicBezierMidpoint,
  cubicBezierMidpointAngle,
  cubicBezierPath,
  fitGraphToViewport,
  GraphHistory,
  INITIAL_VIEWPORT,
  screenToWorld,
  snapPoint,
  worldToScreen,
  zoomViewportAt,
  type GraphDocument,
} from '../index';

describe('veil-graph viewport and snapping', () => {
  it('round-trips screen and world coordinates and keeps cursor anchor fixed when zooming', () => {
    const anchor = { x: 420, y: 260 };
    const before = screenToWorld(anchor, INITIAL_VIEWPORT);
    const zoomed = zoomViewportAt(INITIAL_VIEWPORT, anchor, 1.45);
    const after = screenToWorld(anchor, zoomed);
    expect(after.x).toBeCloseTo(before.x, 5);
    expect(after.y).toBeCloseTo(before.y, 5);
    expect(worldToScreen(after, zoomed).x).toBeCloseTo(anchor.x, 5);
  });

  it('clamps zoom bounds and snaps grid points', () => {
    expect(clampZoom(0.02)).toBe(0.25);
    expect(clampZoom(99)).toBe(2.5);
    expect(clampZoom(Number.NaN)).toBe(1);
    expect(snapPoint({ x: 31, y: 49 }, true, 20)).toEqual({ x: 40, y: 40 });
    expect(snapPoint({ x: 31, y: 49 }, false, 20)).toEqual({ x: 31, y: 49 });
  });
});

describe('veil-graph curves, fitting, and history', () => {
  it('computes bezier paths, midpoints, and tangent angles', () => {
    const from = { x: 100, y: 120 };
    const to = { x: 420, y: 120 };
    expect(cubicBezierPath(from, to)).toContain('M 100 120 C');
    expect(cubicBezierMidpoint(from, to)).toEqual({ x: 260, y: 120 });
    expect(cubicBezierMidpointAngle(from, to)).toBeCloseTo(0, 5);
  });

  it('fits graph bounds cleanly inside a stage', () => {
    const doc: GraphDocument = {
      nodes: [
        { id: 'a', title: 'A', x: 0, y: 0, width: 240, height: 140, inputs: [], outputs: [] },
        { id: 'b', title: 'B', x: 400, y: 160, width: 240, height: 140, inputs: [], outputs: [] },
      ],
      edges: [],
      groups: [],
    };
    const vp = fitGraphToViewport(doc, new Map(), 1000, 600);
    expect(vp.zoom).toBeGreaterThan(0.5);
    expect(vp.zoom).toBeLessThanOrEqual(1.05);
  });

  it('tracks undo and redo history immutably', () => {
    const history = new GraphHistory<number>(3);
    history.push(1);
    expect(history.canUndo).toBe(true);
    history.push(2);
    expect(history.undo(3)).toBe(2);
    expect(history.canRedo).toBe(true);
    expect(history.redo(2)).toBe(3);
  });
});
