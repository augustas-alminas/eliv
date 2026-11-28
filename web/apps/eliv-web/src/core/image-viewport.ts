export interface Size2D {
  readonly w: number;
  readonly h: number;
}

export interface Point2D {
  readonly x: number;
  readonly y: number;
}

export interface ImageViewport {
  readonly mode: 'fit' | 'custom';
  readonly scale: number;
  readonly tx: number;
  readonly ty: number;
}

export const MIN_IMAGE_ZOOM = 0.05;
export const MAX_IMAGE_ZOOM = 16;
export const IMAGE_PIXELATED_THRESHOLD = 2;
export const FIT_VIEWPORT: ImageViewport = { mode: 'fit', scale: 1, tx: 0, ty: 0 };

const FIT_PADDING = 16;
const MIN_VISIBLE_PX = 64;
const CENTER_POINT: Point2D = { x: 0, y: 0 };
const ZOOM_STEPS = [0.1, 0.15, 0.25, 0.33, 0.5, 0.75, 1, 1.5, 2, 3, 4, 6, 8, 12, 16] as const;

export function clampImageZoom(scale: number): number {
  if (!Number.isFinite(scale)) return 1;
  return Math.min(MAX_IMAGE_ZOOM, Math.max(MIN_IMAGE_ZOOM, scale));
}

/**
 * Computes the fit-to-stage scale: large images shrink to fit wholly, small images stay crisp at 100%.
 * Fit is not held to the manual zoom floor, so a very long screenshot still fits instead of being cropped.
 */
export function computeFitScale(stage: Size2D, image: Size2D, padding = FIT_PADDING): number {
  if (image.w <= 0 || image.h <= 0 || stage.w <= 0 || stage.h <= 0) return 1;
  const availW = Math.max(1, stage.w - padding * 2);
  const availH = Math.max(1, stage.h - padding * 2);
  const raw = Math.min(availW / image.w, availH / image.h);
  return Number.isFinite(raw) && raw > 0 ? Math.min(1, raw) : 1;
}

export function effectiveImageScale(vp: ImageViewport, stage: Size2D, image: Size2D | null): number {
  if (vp.mode === 'fit') return image === null ? 1 : computeFitScale(stage, image);
  return clampImageZoom(vp.scale);
}

/** Allows free 2D panning across the stage while always keeping a grab-able margin of the image in view. */
export function clampImagePan(
  tx: number,
  ty: number,
  scale: number,
  stage: Size2D,
  image: Size2D | null,
): { readonly tx: number; readonly ty: number } {
  if (image === null || stage.w <= 0 || stage.h <= 0) return { tx: 0, ty: 0 };
  const scaledW = image.w * scale;
  const scaledH = image.h * scale;
  const keepX = Math.min(MIN_VISIBLE_PX, scaledW / 2);
  const keepY = Math.min(MIN_VISIBLE_PX, scaledH / 2);
  const maxX = Math.max(0, (stage.w + scaledW) / 2 - keepX);
  const maxY = Math.max(0, (stage.h + scaledH) / 2 - keepY);
  return {
    tx: maxX === 0 ? 0 : Math.max(-maxX, Math.min(maxX, tx)),
    ty: maxY === 0 ? 0 : Math.max(-maxY, Math.min(maxY, ty)),
  };
}

export function canPanImage(_scale: number, stage: Size2D, image: Size2D | null): boolean {
  return image !== null && stage.w > 0 && stage.h > 0;
}

/** Zooms to `targetScale` while keeping the image pixel under `pointerOffset` (relative to stage center) fixed. */
export function zoomImageAround(
  vp: ImageViewport,
  stage: Size2D,
  image: Size2D | null,
  targetScale: number,
  pointerOffset: Point2D = CENTER_POINT,
): ImageViewport {
  const s0 = effectiveImageScale(vp, stage, image);
  const s1 = clampImageZoom(targetScale);
  const ratio = s0 > 0 ? s1 / s0 : 1;
  const rawTx = pointerOffset.x - (pointerOffset.x - vp.tx) * ratio;
  const rawTy = pointerOffset.y - (pointerOffset.y - vp.ty) * ratio;
  const clamped = clampImagePan(rawTx, rawTy, s1, stage, image);
  return { mode: 'custom', scale: s1, tx: clamped.tx, ty: clamped.ty };
}

export function panImageBy(
  vp: ImageViewport,
  stage: Size2D,
  image: Size2D | null,
  dx: number,
  dy: number,
): ImageViewport {
  const scale = effectiveImageScale(vp, stage, image);
  const clamped = clampImagePan(vp.tx + dx, vp.ty + dy, scale, stage, image);
  return { mode: vp.mode === 'fit' && clamped.tx === 0 && clamped.ty === 0 ? 'fit' : 'custom', scale, ...clamped };
}

/** Re-centers the image at (0, 0) while preserving the current zoom level. */
export function centerImageViewport(vp: ImageViewport, stage: Size2D, image: Size2D | null): ImageViewport {
  if (vp.mode === 'fit') return FIT_VIEWPORT;
  return { mode: 'custom', scale: effectiveImageScale(vp, stage, image), tx: 0, ty: 0 };
}

export function isImageCentered(vp: ImageViewport): boolean {
  return Math.abs(vp.tx) < 0.5 && Math.abs(vp.ty) < 0.5;
}

/** Steps cleanly from the live displayed scale rather than assuming Fit is 100%. */
export function stepImageZoom(currentScale: number, direction: 1 | -1): number {
  const cur = clampImageZoom(currentScale);
  if (direction === 1) {
    return ZOOM_STEPS.find((step) => step > cur * 1.08) ?? MAX_IMAGE_ZOOM;
  }
  return [...ZOOM_STEPS].toReversed().find((step) => step < cur / 1.08) ?? MIN_IMAGE_ZOOM;
}

/** Converts a DOM WheelEvent delta into a smooth multiplicative zoom factor. */
export function wheelImageZoomFactor(deltaY: number, deltaMode: number, ctrlKey: boolean): number {
  const unit = deltaMode === 1 ? 16 : deltaMode === 2 ? 240 : 1;
  const clamped = Math.max(-240, Math.min(240, deltaY * unit));
  const sensitivity = ctrlKey ? 0.008 : 0.0022;
  return Math.exp(-clamped * sensitivity);
}

/** Double-click toggles between Fit and 100% anchored at the clicked pixel. */
export function toggleDoubleClickZoom(
  vp: ImageViewport,
  stage: Size2D,
  image: Size2D | null,
  pointerOffset: Point2D,
): ImageViewport {
  const current = effectiveImageScale(vp, stage, image);
  if (vp.mode === 'fit' && current < 0.98) {
    return zoomImageAround(vp, stage, image, 1, pointerOffset);
  }
  if (vp.mode === 'fit') {
    return zoomImageAround(vp, stage, image, 2, pointerOffset);
  }
  return FIT_VIEWPORT;
}

export function formatZoomPercent(scale: number): string {
  return `${String(Math.round(scale * 100))}%`;
}
