/** The box a floating surface is placed against, in window coordinates. */
export interface Rect {
  readonly top: number;
  readonly left: number;
  readonly width: number;
  readonly height: number;
}

export interface Size {
  readonly width: number;
  readonly height: number;
}

export type Side = 'above' | 'below' | 'right' | 'left';
export type Align = 'start' | 'center' | 'end';

export interface PlaceOptions {
  /** The side tried first: a tooltip reads above, a menu opens below, a rail hover card opens to the right. */
  readonly side: Side;
  /** Along the anchor's cross-axis: its start edge, its centre, or its end edge. */
  readonly align: Align;
  /** Between the anchor and the surface. */
  readonly gap: number;
  /** Kept free between the surface and the window's edges. */
  readonly margin: number;
}

export interface Placement {
  readonly top: number;
  readonly left: number;
  readonly side: Side;
}

function alignAlong(anchorStart: number, anchorSpan: number, sizeSpan: number, align: Align): number {
  if (align === 'start') return anchorStart;
  if (align === 'end') return anchorStart + anchorSpan - sizeSpan;
  return anchorStart + (anchorSpan - sizeSpan) / 2;
}

function chooseAxisSide<T extends Side>(
  preferred: T,
  other: T,
  fitsPreferred: boolean,
  fitsOther: boolean,
  roomPreferred: number,
  roomOther: number,
): T {
  if (fitsPreferred) return preferred;
  if (fitsOther) return other;
  return roomPreferred >= roomOther ? preferred : other;
}

function placeVertical(anchor: Rect, size: Size, view: Size, options: PlaceOptions): Placement {
  const above = anchor.top - options.gap - size.height;
  const below = anchor.top + anchor.height + options.gap;
  const fitsAbove = above >= options.margin;
  const fitsBelow = below + size.height <= view.height - options.margin;
  const roomAbove = anchor.top;
  const roomBelow = view.height - anchor.top - anchor.height;
  const side =
    options.side === 'above'
      ? chooseAxisSide('above', 'below', fitsAbove, fitsBelow, roomAbove, roomBelow)
      : chooseAxisSide('below', 'above', fitsBelow, fitsAbove, roomBelow, roomAbove);
  const along = alignAlong(anchor.left, anchor.width, size.width, options.align);
  return {
    top: clamp(side === 'above' ? above : below, options.margin, view.height - options.margin - size.height),
    left: clamp(along, options.margin, view.width - options.margin - size.width),
    side,
  };
}

function placeHorizontal(anchor: Rect, size: Size, view: Size, options: PlaceOptions): Placement {
  const leftPos = anchor.left - options.gap - size.width;
  const rightPos = anchor.left + anchor.width + options.gap;
  const fitsLeft = leftPos >= options.margin;
  const fitsRight = rightPos + size.width <= view.width - options.margin;
  const roomLeft = anchor.left;
  const roomRight = view.width - anchor.left - anchor.width;
  const side =
    options.side === 'left'
      ? chooseAxisSide('left', 'right', fitsLeft, fitsRight, roomLeft, roomRight)
      : chooseAxisSide('right', 'left', fitsRight, fitsLeft, roomRight, roomLeft);
  const along = alignAlong(anchor.top, anchor.height, size.height, options.align);
  return {
    top: clamp(along, options.margin, view.height - options.margin - size.height),
    left: clamp(side === 'left' ? leftPos : rightPos, options.margin, view.width - options.margin - size.width),
    side,
  };
}

/** Where a surface sits beside its anchor: on the preferred side when it fits there, on the other when only that one
 * fits, otherwise on the roomier side; then held inside the window along both axes. */
export function place(anchor: Rect, size: Size, view: Size, options: PlaceOptions): Placement {
  if (options.side === 'left' || options.side === 'right') return placeHorizontal(anchor, size, view, options);
  return placeVertical(anchor, size, view, options);
}

/** A surface larger than the room it is held in starts at the room's near edge rather than past it. */
function clamp(value: number, low: number, high: number): number {
  return Math.max(low, Math.min(value, high));
}
