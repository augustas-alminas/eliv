/* Veil's colour scales: twelve steps per hue for each theme, solved in OKLCH so a step means the same
   lightness in every hue. Step 1 is the app's ground, 12 its strongest text; 9 is the solid fill. Run:
   node --experimental-strip-types spec/tools/scales.ts [--css]
   The roles in packages/veil-tokens/src/tokens.css are picked from these steps; the tests there judge them. */

/** Lightness per step. Steps 9 to 11 carry the jobs that differ by kind: on a neutral they are the control edge, meta
 * text and secondary text; on a hue the solid fill, its hover and the hue's text. Text at night sits just over its
 * floor rather than at the top of the range: step 12 at 0.93 still reads at Lc 90 on every tinted ground, where 0.965
 * glared at Lc 99. */
const LIGHTNESS = {
  light: { base: [0.993, 0.982, 0.964, 0.946, 0.928, 0.905, 0.872, 0.81, 0, 0, 0, 0.235] },
  dark: { base: [0.17, 0.195, 0.228, 0.254, 0.28, 0.31, 0.355, 0.43, 0, 0, 0, 0.93] },
} as const;

/** At night a hue's text drops to 0.86, the least that holds Lc 75 on its own tinted ground, so it can carry more of
 * its hue (SHARE below) instead of washing out to a pastel. */
const NINE_TO_ELEVEN = {
  neutral: { light: [0.64, 0.565, 0.465], dark: [0.6, 0.72, 0.853] },
  hue: { light: [0.52, 0.48, 0.45], dark: [0.54, 0.575, 0.86] },
} as const;

/** A hue's mark: a status dot, a progress fill, an accent edge, the focus ring. It sits on hairlines and grounds, so it
 * is solved for WCAG's 3:1 there rather than for text on it, which the solid fill is. */
const MARK = { light: 0.52, dark: 0.69 } as const;

/** Disabled ink: lighter than meta text, yet at Lc 30 on every ground a disabled control sits on, the sunken well
 * included, which step 8 misses by day. */
const DISABLED = { light: 0.78, dark: 0.6 } as const;

type Ladder = Readonly<Record<'light' | 'dark', readonly [number, number, number]>>;

interface Hue {
  readonly name: string;
  readonly hue: number;
  readonly kind: 'neutral' | 'hue';
  /** Chroma at each of the twelve steps, light theme then dark. */
  readonly chroma: { readonly light: readonly number[]; readonly dark: readonly number[] };
  /** Its own lightness for steps 9 to 11, where its fill differs from the kind's: the accent's is deep by day and pale
   * at night, carrying dark text there. */
  readonly fill?: Ladder;
}

const neutral = (light: number, dark: number): Hue['chroma'] => ({
  light: Array.from({ length: 12 }, (_, step) => (step >= 8 ? light * 1.6 : light)),
  dark: Array.from({ length: 12 }, (_, step) => (step >= 8 ? dark * 1.4 : dark)),
});

/** A hue's chroma at each step, as a share of its peak: the washes stay as quiet as the hue is. */
const SHARE = {
  light: [0.04, 0.1, 0.2, 0.28, 0.36, 0.44, 0.54, 0.7, 1, 0.95, 0.9, 0.42],
  dark: [0.1, 0.16, 0.3, 0.4, 0.48, 0.56, 0.66, 0.8, 1, 0.95, 0.9, 0.22],
} as const;

const muted = (peak: number): Hue['chroma'] => ({
  light: SHARE.light.map((share) => share * peak),
  dark: SHARE.dark.map((share) => share * peak),
});

/** A muted violet over neutrals tinted toward it; the states quietened to match, red turned toward rose. */
export const HUES: readonly Hue[] = [
  { name: 'gray', hue: 300, kind: 'neutral', chroma: neutral(0.005, 0.008) },
  {
    name: 'accent',
    hue: 300,
    kind: 'hue',
    chroma: { light: muted(0.075).light, dark: muted(0.055).dark },
    fill: { light: [0.44, 0.4, 0.46], dark: [0.86, 0.9, 0.885] },
  },
  { name: 'green', hue: 155, kind: 'hue', chroma: muted(0.09) },
  { name: 'amber', hue: 75, kind: 'hue', chroma: muted(0.1) },
  { name: 'red', hue: 18, kind: 'hue', chroma: muted(0.12) },
  { name: 'blue', hue: 255, kind: 'hue', chroma: muted(0.075) },
];

function toLinear(lightness: number, chroma: number, hue: number): readonly [number, number, number] {
  const a = chroma * Math.cos((hue * Math.PI) / 180);
  const b = chroma * Math.sin((hue * Math.PI) / 180);
  const l = (lightness + 0.396_337_777_4 * a + 0.215_803_757_3 * b) ** 3;
  const m = (lightness - 0.105_561_345_8 * a - 0.063_854_172_8 * b) ** 3;
  const s = (lightness - 0.089_484_177_5 * a - 1.291_485_548 * b) ** 3;
  return [
    4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
    -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
    -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701 * s,
  ];
}

const inGamut = (rgb: readonly number[]): boolean => rgb.every((channel) => channel >= -1e-4 && channel <= 1 + 1e-4);

/** The colour at a lightness and hue, its chroma reduced until sRGB can show it. */
export function hex(lightness: number, chroma: number, hue: number): string {
  let [low, high] = [0, chroma];
  if (!inGamut(toLinear(lightness, chroma, hue))) {
    for (let round = 0; round < 30; round += 1) {
      const mid = (low + high) / 2;
      if (inGamut(toLinear(lightness, mid, hue))) low = mid;
      else high = mid;
    }
  } else low = chroma;
  const encode = (channel: number): string => {
    const clamped = Math.min(1, Math.max(0, channel));
    const value = clamped <= 0.003_130_8 ? 12.92 * clamped : 1.055 * clamped ** (1 / 2.4) - 0.055;
    return Math.round(value * 255)
      .toString(16)
      .padStart(2, '0');
  };
  return `#${toLinear(lightness, low, hue).map(encode).join('')}`;
}

export function scale(hue: Hue, theme: 'light' | 'dark'): string[] {
  const own = hue.fill?.[theme] ?? NINE_TO_ELEVEN[hue.kind][theme];
  return LIGHTNESS[theme].base.map((base, step) =>
    hex(step >= 8 && step <= 10 ? (own[step - 8] ?? base) : base, hue.chroma[theme][step] ?? 0, hue.hue),
  );
}

type Theme = 'light' | 'dark';

export function mark(hue: Hue, theme: Theme): string {
  return hex(MARK[theme], hue.chroma[theme][8] ?? 0, hue.hue);
}

/** A role's value: a step of a scale (or its mark), a fixed colour, or a scale step at an alpha. */
type Pick =
  | readonly [scale: string, step: number | 'mark' | 'disabled']
  | string
  | readonly [scale: string, step: number, alpha: number];

/** Every colour role the system names, light then dark. Components read roles, never steps. */
export const ROLES: Readonly<Record<string, Readonly<Record<Theme, Pick>>>> = {
  ground: { light: ['gray', 1], dark: ['gray', 2] },
  surface: { light: '#ffffff', dark: ['gray', 3] },
  nav: { light: ['gray', 2], dark: ['gray', 1] },
  sunken: { light: ['gray', 3], dark: ['gray', 1] },
  hover: { light: ['gray', 12, 0.045], dark: ['gray', 12, 0.06] },
  pressed: { light: ['gray', 12, 0.08], dark: ['gray', 12, 0.1] },
  selected: { light: ['accent', 3], dark: ['accent', 3] },
  line: { light: ['gray', 6], dark: ['gray', 6] },
  'line-strong': { light: ['gray', 8], dark: ['gray', 8] },
  // A raised surface's edge: the hairline by day, where the drop does the raising; a step stronger at night, where a
  // dark drop on a dark ground does not show.
  'line-raised': { light: ['gray', 6], dark: ['gray', 8] },
  // A switch's knob: white by day, the lightest grey at night, each at 3:1 on the off track's control grey.
  knob: { light: '#ffffff', dark: ['gray', 12] },
  'line-control': { light: ['gray', 9], dark: ['gray', 9] },
  ink: { light: ['gray', 12], dark: ['gray', 12] },
  'mark-mono': { light: ['gray', 12], dark: '#ffffff' },
  'ink-2': { light: ['gray', 11], dark: ['gray', 11] },
  'ink-3': { light: ['gray', 10], dark: ['gray', 10] },
  'ink-disabled': { light: ['gray', 'disabled'], dark: ['gray', 'disabled'] },
  'accent-ink': { light: ['accent', 11], dark: ['accent', 11] },
  'accent-fill': { light: ['accent', 9], dark: ['accent', 9] },
  'accent-fill-hover': { light: ['accent', 10], dark: ['accent', 10] },
  'on-accent': { light: '#ffffff', dark: ['gray', 1] },
  'on-mark': { light: '#ffffff', dark: ['gray', 1] },
  'accent-soft': { light: ['accent', 3], dark: ['accent', 4] },
  'accent-soft-ink': { light: ['accent', 11], dark: ['accent', 11] },
  'accent-edge': { light: ['accent', 'mark'], dark: ['accent', 'mark'] },
  focus: { light: ['accent', 'mark'], dark: ['accent', 'mark'] },
  'danger-fill': { light: ['red', 9], dark: ['red', 9] },
  'on-danger': { light: '#ffffff', dark: '#ffffff' },
  'ok-ink': { light: ['green', 11], dark: ['green', 11] },
  'ok-bg': { light: ['green', 3], dark: ['green', 3] },
  'ok-dot': { light: ['green', 'mark'], dark: ['green', 'mark'] },
  'warn-ink': { light: ['amber', 11], dark: ['amber', 11] },
  'warn-bg': { light: ['amber', 3], dark: ['amber', 3] },
  'warn-dot': { light: ['amber', 'mark'], dark: ['amber', 'mark'] },
  'fail-ink': { light: ['red', 11], dark: ['red', 11] },
  'fail-bg': { light: ['red', 3], dark: ['red', 3] },
  'fail-dot': { light: ['red', 'mark'], dark: ['red', 'mark'] },
  'info-ink': { light: ['blue', 11], dark: ['blue', 11] },
  'info-bg': { light: ['blue', 3], dark: ['blue', 3] },
  'info-dot': { light: ['blue', 'mark'], dark: ['blue', 'mark'] },
  'neutral-ink': { light: ['gray', 11], dark: ['gray', 12] },
  'neutral-bg': { light: ['gray', 3], dark: ['gray', 4] },
  'neutral-dot': { light: ['gray', 9], dark: ['gray', 9] },
  inverse: { light: ['gray', 12], dark: ['gray', 12] },
  'on-inverse': { light: ['gray', 1], dark: ['gray', 1] },
  'inverse-hover': { light: ['gray', 1, 0.14], dark: ['gray', 1, 0.12] },
  'diff-add-bg': { light: ['green', 3], dark: ['green', 3] },
  'diff-del-bg': { light: ['red', 3], dark: ['red', 3] },
  'diff-add-mark': { light: ['green', 'mark'], dark: ['green', 'mark'] },
  'diff-del-mark': { light: ['red', 'mark'], dark: ['red', 'mark'] },
  // A matrix's fill: five accent steps from faint to strong, each holding the cell's figure in ink at Lc 75. The fill
  // says a value's size; whether it is better the matrix says in words.
  'matrix-1': { light: ['accent', 2], dark: ['accent', 4] },
  'matrix-2': { light: ['accent', 4], dark: ['accent', 5] },
  'matrix-3': { light: ['accent', 5], dark: ['accent', 6] },
  'matrix-4': { light: ['accent', 6], dark: ['accent', 7] },
  'matrix-5': { light: ['accent', 7], dark: ['accent', 8] },
  scrim: { light: ['gray', 12, 0.36], dark: ['gray', 1, 0.66] },
  'topbar-veil': { light: ['gray', 1, 0.9], dark: ['gray', 2, 0.9] },
};

/** Shadows are colour too: one hairline drop for a raised control, one soft lift for a floating layer. */
const SHADOWS: Readonly<Record<string, Readonly<Record<Theme, string>>>> = {
  'shadow-raise': { light: '0 1px 1px rgba(13, 14, 18, 0.06)', dark: '0 1px 1px rgba(0, 0, 0, 0.5)' },
  'shadow-pop': {
    light: '0 1px 2px rgba(13, 14, 18, 0.06), 0 6px 24px rgba(13, 14, 18, 0.12)',
    dark: '0 1px 2px rgba(0, 0, 0, 0.5), 0 8px 28px rgba(0, 0, 0, 0.55)',
  },
};

function resolve(pick: Pick, theme: Theme): string {
  if (typeof pick === 'string') return pick;
  const [name, step, alpha] = pick;
  const hue = HUES.find((candidate) => candidate.name === name);
  if (hue === undefined) throw new Error(`no scale named ${name}`);
  const value =
    step === 'mark'
      ? mark(hue, theme)
      : step === 'disabled'
        ? hex(DISABLED[theme], hue.chroma[theme][8] ?? 0, hue.hue)
        : scale(hue, theme)[step - 1];
  if (value === undefined) throw new Error(`${name} has no step ${String(step)}`);
  if (alpha === undefined) return value;
  const [red, green, blue] = [1, 3, 5].map((at) => Number.parseInt(value.slice(at, at + 2), 16));
  return `rgba(${String(red)}, ${String(green)}, ${String(blue)}, ${String(alpha)})`;
}

/** The custom properties for one theme, in the order tokens.css writes them. */
export function roleLines(theme: Theme): string[] {
  return [
    ...Object.entries(ROLES).map(([name, picks]) => `--vl-${name}: ${resolve(picks[theme], theme)};`),
    ...Object.entries(SHADOWS).map(([name, values]) => `--vl-${name}: ${values[theme]};`),
  ];
}

if (import.meta.main) {
  if (process.argv.includes('--css')) {
    for (const theme of ['light', 'dark'] as const) console.log(`/* ${theme} */\n${roleLines(theme).join('\n')}\n`);
  } else {
    for (const theme of ['light', 'dark'] as const) {
      console.log(`\n${theme}`);
      for (const hue of HUES) console.log(`${hue.name.padEnd(7)} ${scale(hue, theme).join(' ')}`);
    }
  }
}
