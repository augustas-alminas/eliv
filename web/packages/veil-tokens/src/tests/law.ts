/* The readability law and the non-text law, as instruments and as the pairs they judge. readability.test.ts and
   edges.test.ts hold tokens.css to them; registers.test.ts holds each candidate register to the same pairs. */

function channels(hex: string): readonly [number, number, number] {
  const match = /^#([\da-f]{2})([\da-f]{2})([\da-f]{2})$/iu.exec(hex);
  if (match === null) throw new Error(`not a six-digit colour: ${hex}`);
  const [red = 0, green = 0, blue = 0] = [match[1], match[2], match[3]].map(
    (channel) => Number.parseInt(channel ?? '0', 16) / 255,
  );
  return [red, green, blue];
}

/** APCA 0.0.98G-4g: an sRGB colour's estimated screen luminance. */
function screenLuminance(hex: string): number {
  const [red, green, blue] = channels(hex).map((channel) => channel ** 2.4);
  return 0.212_672_9 * (red ?? 0) + 0.715_152_2 * (green ?? 0) + 0.072_175 * (blue ?? 0);
}

/** APCA's published exponent for its near-black clamp: 1.414 exactly, not the square root of two. */
// oxlint-disable-next-line approx-constant -- the formula's own constant; Math.SQRT2 would move every reading
const BLACK_CLAMP = 1.414;

function soften(y: number): number {
  return y > 0.022 ? y : y + (0.022 - y) ** BLACK_CLAMP;
}

/** APCA 0.0.98G-4g contrast of text on a ground, as signed Lc: positive for dark text, negative for light. */
export function contrast(text: string, ground: string): number {
  const ink = soften(screenLuminance(text));
  const paper = soften(screenLuminance(ground));
  if (Math.abs(paper - ink) < 0.0005) return 0;
  if (paper > ink) {
    const raw = (paper ** 0.56 - ink ** 0.57) * 1.14;
    return raw < 0.1 ? 0 : (raw - 0.027) * 100;
  }
  const raw = (paper ** 0.65 - ink ** 0.62) * 1.14;
  return raw > -0.1 ? 0 : (raw + 0.027) * 100;
}

/** WCAG 2.x relative luminance. */
function relativeLuminance(hex: string): number {
  const [red, green, blue] = channels(hex).map((value) =>
    value <= 0.040_45 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4,
  );
  return 0.2126 * (red ?? 0) + 0.7152 * (green ?? 0) + 0.0722 * (blue ?? 0);
}

/** WCAG 2.x contrast ratio between two colours, either order. */
export function ratio(one: string, other: string): number {
  const [light, dark] = [relativeLuminance(one), relativeLuminance(other)].toSorted((a, b) => b - a);
  return ((light ?? 0) + 0.05) / ((dark ?? 0) + 0.05);
}

export interface Reading {
  readonly ink: string;
  readonly on: string;
  readonly floor: number;
}

/** At night meta text and labels may sit at Lc 50 rather than 60, so they step back from primary text the way a dark
 * tool's muted text does, instead of glaring beside it. Every other floor holds in both themes. */
const NIGHT_FLOORS: Readonly<Record<string, number>> = { 'ink-3': 50 };

/** Each ink on every ground a component sets it on: primary text Lc 90, secondary 75, meta and labels 60 (50 at night,
 * readingsIn), a disabled label 30. */
export const READINGS: readonly Reading[] = [
  ...['ground', 'surface', 'nav', 'sunken'].map((on) => ({ ink: 'ink', on, floor: 90 })),
  ...['ground', 'surface', 'nav'].map((on) => ({ ink: 'ink-2', on, floor: 75 })),
  ...['ground', 'surface', 'nav', 'sunken', 'accent-soft'].map((on) => ({ ink: 'ink-3', on, floor: 60 })),
  ...['ground', 'surface'].map((on) => ({ ink: 'accent-ink', on, floor: 75 })),
  { ink: 'accent-soft-ink', on: 'accent-soft', floor: 75 },
  { ink: 'on-accent', on: 'accent-fill', floor: 75 },
  { ink: 'on-accent', on: 'accent-fill-hover', floor: 75 },
  { ink: 'on-danger', on: 'danger-fill', floor: 75 },
  ...['ok', 'warn', 'fail', 'info', 'neutral'].map((tone) => ({ ink: `${tone}-ink`, on: `${tone}-bg`, floor: 75 })),
  { ink: 'ink', on: 'neutral-bg', floor: 75 },
  // A notice sits on its tone's ground: its title in ink, its words in ink-2, its dismiss in ink-3.
  ...['ok', 'warn', 'fail', 'info'].flatMap((tone) => [
    { ink: 'ink', on: `${tone}-bg`, floor: 90 },
    { ink: 'ink-2', on: `${tone}-bg`, floor: 75 },
    { ink: 'ink-3', on: `${tone}-bg`, floor: 60 },
  ]),
  ...['ground', 'surface'].map((on) => ({ ink: 'fail-ink', on, floor: 60 })),
  ...['ok-ink', 'info-ink'].map((ink) => ({ ink, on: 'surface', floor: 75 })),
  // A matrix's figures, on each of its five fills.
  ...[1, 2, 3, 4, 5].map((step) => ({ ink: 'ink', on: `matrix-${String(step)}`, floor: 75 })),
  ...['ground'].map((on) => ({ ink: 'ok-ink', on, floor: 60 })),
  { ink: 'on-inverse', on: 'inverse', floor: 75 },
  ...['diff-add-bg', 'diff-del-bg'].map((on) => ({ ink: 'ink', on, floor: 75 })),
  ...['ground', 'surface', 'nav', 'sunken'].map((on) => ({ ink: 'ink-disabled', on, floor: 30 })),
];

/** The readings with each floor as it stands in a theme. */
export function readingsIn(theme: 'light' | 'dark'): readonly Reading[] {
  return READINGS.map(({ ink, on, floor }) => ({
    ink,
    on,
    floor: theme === 'dark' ? Math.min(floor, NIGHT_FLOORS[ink] ?? floor) : floor,
  }));
}

const GROUNDS = ['ground', 'surface', 'nav', 'sunken'];

/** Each mark and what it can sit on, at WCAG 2.2's 3:1 (SC 1.4.11); a progress fill sits on its track, the hairline. */
export const MARKS: readonly (readonly [mark: string, on: string])[] = [
  ...['line-control', 'focus', 'accent-edge'].flatMap((mark) => GROUNDS.map((on) => [mark, on] as const)),
  ...['ok', 'warn', 'fail', 'info', 'neutral'].flatMap((tone) => GROUNDS.map((on) => [`${tone}-dot`, on] as const)),
  ...['accent-edge', 'ok-dot', 'warn-dot', 'fail-dot'].map((fill) => [fill, 'line'] as const),
  ...['ok', 'warn', 'fail', 'info'].map((tone) => [`${tone}-dot`, `${tone}-bg`] as const),
  ...['ok', 'warn', 'fail', 'accent-edge'].map(
    (tone) => ['on-mark', tone === 'accent-edge' ? tone : `${tone}-dot`] as const,
  ),
  ['on-accent', 'line-control'],
  // A switch's knob on its off track: the moving part must read against the control grey it slides over.
  ['knob', 'line-control'],
  ['on-accent', 'accent-fill'],
  // The marked cell's frame, inside the cell on whichever fill it has: ink, since the accent edge misses 3:1 on the
  // strongest fill at night, and an accent frame would read as focus.
  ...[1, 2, 3, 4, 5].map((step) => ['ink', `matrix-${String(step)}`] as const),
];
