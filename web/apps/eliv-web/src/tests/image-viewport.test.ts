import { describe, expect, it } from 'vitest';
import {
  canPanImage,
  centerImageViewport,
  clampImagePan,
  computeFitScale,
  effectiveImageScale,
  FIT_VIEWPORT,
  formatZoomPercent,
  isImageCentered,
  panImageBy,
  stepImageZoom,
  toggleDoubleClickZoom,
  wheelImageZoomFactor,
  zoomImageAround,
} from '$core';

const STAGE = { w: 600, h: 400 };
const LARGE = { w: 2400, h: 1600 };
const SMALL = { w: 120, h: 80 };

describe('image-viewport zoom math', () => {
  it('computes fit scale cleanly for large and small images', () => {
    const fitLarge = computeFitScale(STAGE, LARGE);
    expect(fitLarge).toBeCloseTo((400 - 32) / 1600, 4);
    expect(fitLarge).toBeLessThan(0.25);

    expect(computeFitScale(STAGE, SMALL)).toBe(1);
    expect(effectiveImageScale(FIT_VIEWPORT, STAGE, LARGE)).toBeCloseTo(fitLarge, 4);
  });

  it('steps zoom smoothly from the actual fitted scale instead of jumping from 100%', () => {
    // Fit scale for LARGE in STAGE is ~0.23.
    const fitLarge = computeFitScale(STAGE, LARGE);
    expect(stepImageZoom(fitLarge, 1)).toBe(0.25);
    expect(stepImageZoom(fitLarge, -1)).toBe(0.15);
    expect(stepImageZoom(1, 1)).toBe(1.5);
    expect(stepImageZoom(1, -1)).toBe(0.75);
  });

  it('maps wheel deltas and formats zoom percentages', () => {
    expect(wheelImageZoomFactor(-100, 0, false)).toBeGreaterThan(1.1);
    expect(wheelImageZoomFactor(100, 0, false)).toBeLessThan(0.9);
    expect(wheelImageZoomFactor(-20, 0, true)).toBeGreaterThan(1.1);
    expect(formatZoomPercent(0.636)).toBe('64%');
    expect(formatZoomPercent(1)).toBe('100%');
  });
});

describe('image-viewport pan and anchor', () => {
  it('keeps the pixel under the pointer anchored when zooming in', () => {
    const pointer = { x: 100, y: -50 };
    const startScale = effectiveImageScale(FIT_VIEWPORT, STAGE, LARGE);
    const zoomed = zoomImageAround(FIT_VIEWPORT, STAGE, LARGE, 1, pointer);
    expect(zoomed.mode).toBe('custom');
    expect(zoomed.scale).toBe(1);

    // Pixel originally under pointer at (ix, iy) stays near pointer after scaling.
    const ix = pointer.x / startScale;
    const iy = pointer.y / startScale;
    expect(zoomed.tx + ix * zoomed.scale).toBeCloseTo(pointer.x, 2);
    expect(zoomed.ty + iy * zoomed.scale).toBeCloseTo(pointer.y, 2);
  });

  it('allows free 2D panning even on smaller images while keeping a margin visible', () => {
    expect(canPanImage(1, STAGE, SMALL)).toBe(true);
    expect(canPanImage(1, STAGE, LARGE)).toBe(true);
    expect(canPanImage(1, STAGE, null)).toBe(false);

    // Small image can still be dragged freely in X and Y without locking to 0.
    expect(clampImagePan(150, -90, 1, STAGE, SMALL)).toEqual({ tx: 150, ty: -90 });
    // Extreme drags keep at least min(64, half-image) inside the stage.
    expect(clampImagePan(9999, -9999, 1, STAGE, SMALL)).toEqual({ tx: 300, ty: -200 });
    expect(clampImagePan(9999, -9999, 1, STAGE, LARGE)).toEqual({
      tx: (STAGE.w + LARGE.w) / 2 - 64,
      ty: -((STAGE.h + LARGE.h) / 2 - 64),
    });
  });

  it('pans freely from fit or custom mode, re-centers preserving zoom, and toggles Fit and 100%', () => {
    const pannedFromFit = panImageBy(FIT_VIEWPORT, STAGE, SMALL, 50, -30);
    expect(pannedFromFit).toEqual({ mode: 'custom', scale: 1, tx: 50, ty: -30 });
    expect(isImageCentered(pannedFromFit)).toBe(false);

    const zoomedAndPanned = panImageBy(zoomImageAround(FIT_VIEWPORT, STAGE, LARGE, 2), STAGE, LARGE, 90, -60);
    const centered = centerImageViewport(zoomedAndPanned, STAGE, LARGE);
    expect(centered).toEqual({ mode: 'custom', scale: 2, tx: 0, ty: 0 });
    expect(isImageCentered(centered)).toBe(true);

    const toActual = toggleDoubleClickZoom(FIT_VIEWPORT, STAGE, LARGE, { x: 40, y: 20 });
    expect(toActual.scale).toBe(1);
    expect(toggleDoubleClickZoom(toActual, STAGE, LARGE, { x: 40, y: 20 })).toEqual(FIT_VIEWPORT);
    expect(toggleDoubleClickZoom(FIT_VIEWPORT, STAGE, SMALL, { x: 0, y: 0 }).scale).toBe(2);
  });
});
