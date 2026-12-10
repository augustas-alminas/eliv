import type { UsageBucketPoint, UsageChartMode, UsageTotals } from './usage-types';

export interface ChartTick {
  readonly value: number;
  readonly y: number;
}

export interface ChartPoint {
  readonly index: number;
  readonly point: UsageBucketPoint;
  readonly x: number;
  readonly y: number;
  readonly secondaryY: number;
  readonly centerPct: number;
  readonly value: number;
  readonly active: boolean;
}

export interface ChartGeometry {
  readonly viewW: number;
  readonly viewH: number;
  readonly padLeft: number;
  readonly padRight: number;
  readonly padTop: number;
  readonly padBottom: number;
  readonly plotW: number;
  readonly plotH: number;
  readonly baselineY: number;
  readonly ticks: readonly ChartTick[];
  readonly xTickIndices: readonly number[];
  readonly points: readonly ChartPoint[];
  readonly linePath: string;
  readonly areaPath: string;
  readonly secondaryAreaPath: string;
  readonly avgValue: number | null;
  readonly avgY: number | null;
}

export interface TokenMixPart {
  readonly part: 'cache-read' | 'cache-write' | 'uncached' | 'output';
  readonly label: string;
  readonly tokens: number;
  readonly pct: number;
}

const VIEW_H = 264;
const PAD_LEFT = 56;
const PAD_RIGHT = 18;
const PAD_TOP = 20;
const PAD_BOTTOM = 30;
const PLOT_H = VIEW_H - PAD_TOP - PAD_BOTTOM;
const BASELINE_Y = PAD_TOP + PLOT_H;

const NICE_STEPS = [1, 1.2, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10] as const;

function niceMax(raw: number): number {
  if (!Number.isFinite(raw) || raw <= 0) return 1;
  const exp = Math.floor(Math.log10(raw));
  const pow = 10 ** exp;
  const frac = raw / pow;
  const step = NICE_STEPS.find((s) => frac <= s) ?? 10;
  return step * pow;
}

function buildTicks(
  maxVal: number,
  useLog: boolean,
): { readonly ticks: readonly ChartTick[]; readonly scaleY: (v: number) => number } {
  if (useLog && maxVal > 0) {
    const minPow = maxVal >= 1000 ? 0 : -1;
    const maxPow = Math.max(minPow + 1, Math.ceil(Math.log10(maxVal)));
    const span = maxPow - minPow;
    const scaleY = (v: number): number => {
      if (v <= 0) return BASELINE_Y;
      const clamped = Math.max(10 ** minPow, v);
      const norm = Math.min(1, Math.max(0.03, (Math.log10(clamped) - minPow) / span));
      return BASELINE_Y - norm * PLOT_H;
    };
    const step = span > 4 ? Math.ceil(span / 3) : 1;
    const ticks: ChartTick[] = [{ value: 0, y: BASELINE_Y }];
    for (let p = minPow + step; p <= maxPow; p += step) {
      const val = 10 ** p;
      ticks.push({ value: val, y: scaleY(val) });
    }
    if ((ticks.at(-1)?.value ?? 0) < 10 ** maxPow) {
      ticks.push({ value: 10 ** maxPow, y: PAD_TOP });
    }
    return { ticks, scaleY };
  }
  const top = niceMax(maxVal);
  const scaleY = (v: number): number => (v <= 0 ? BASELINE_Y : BASELINE_Y - Math.min(1, v / top) * PLOT_H);
  const ticks: ChartTick[] = [0, top / 4, top / 2, (top * 3) / 4, top].map((value) => ({
    value,
    y: scaleY(value),
  }));
  return { ticks, scaleY };
}

function pickXTickIndices(count: number, viewW: number): readonly number[] {
  if (count <= 0) return [];
  const maxLabels = Math.max(4, Math.min(8, Math.floor((viewW - PAD_LEFT - PAD_RIGHT) / 110)));
  if (count <= maxLabels) return Array.from({ length: count }, (_, i) => i);
  const out = new Set<number>([0, count - 1]);
  const step = Math.max(1, Math.round((count - 1) / (maxLabels - 1)));
  for (let i = step; i < count - 1; i += step) {
    if (count - 1 - i >= Math.ceil(step * 0.55)) out.add(i);
  }
  return [...out].toSorted((a, b) => a - b);
}

/** Fritsch-Carlson monotone cubic spline so the curve stays smooth and never dips below baseline. */
function computeTangents(coords: readonly { readonly x: number; readonly y: number }[]): readonly number[] {
  const n = coords.length;
  if (n < 2) return coords.map(() => 0);
  const secants: number[] = [];
  for (let i = 0; i < n - 1; i++) {
    const a = coords[i]!;
    const b = coords[i + 1]!;
    const dx = b.x - a.x;
    secants.push(dx === 0 ? 0 : (b.y - a.y) / dx);
  }
  const m = Array.from({ length: n }, () => 0);
  m[0] = secants[0] ?? 0;
  m[n - 1] = secants[n - 2] ?? 0;
  for (let i = 1; i < n - 1; i++) {
    const prev = secants[i - 1] ?? 0;
    const next = secants[i] ?? 0;
    m[i] = prev * next <= 0 ? 0 : (prev + next) / 2;
  }
  for (let i = 0; i < n - 1; i++) {
    const s = secants[i] ?? 0;
    if (s === 0) {
      m[i] = 0;
      m[i + 1] = 0;
    } else {
      const a = (m[i] ?? 0) / s;
      const b = (m[i + 1] ?? 0) / s;
      const h = Math.hypot(a, b);
      if (h > 3) {
        m[i] = (3 / h) * a * s;
        m[i + 1] = (3 / h) * b * s;
      }
    }
  }
  return m;
}

function buildSplinePath(
  coords: readonly { readonly x: number; readonly y: number }[],
  closeBaseline: boolean,
): string {
  if (coords.length === 0) return '';
  const first = coords[0]!;
  if (coords.length === 1) {
    return closeBaseline
      ? `M ${first.x.toFixed(1)} ${BASELINE_Y.toFixed(1)} L ${first.x.toFixed(1)} ${first.y.toFixed(1)} L ${first.x.toFixed(1)} ${BASELINE_Y.toFixed(1)} Z`
      : `M ${first.x.toFixed(1)} ${first.y.toFixed(1)}`;
  }
  const tangents = computeTangents(coords);
  const parts: string[] = [`M ${first.x.toFixed(1)} ${first.y.toFixed(1)}`];
  for (let i = 0; i < coords.length - 1; i++) {
    const p0 = coords[i]!;
    const p1 = coords[i + 1]!;
    const dx = (p1.x - p0.x) / 3;
    const c1x = p0.x + dx;
    const c1y = Math.min(BASELINE_Y, Math.max(PAD_TOP, p0.y + (tangents[i] ?? 0) * dx));
    const c2x = p1.x - dx;
    const c2y = Math.min(BASELINE_Y, Math.max(PAD_TOP, p1.y - (tangents[i + 1] ?? 0) * dx));
    parts.push(
      `C ${c1x.toFixed(1)} ${c1y.toFixed(1)}, ${c2x.toFixed(1)} ${c2y.toFixed(1)}, ${p1.x.toFixed(1)} ${p1.y.toFixed(1)}`,
    );
  }
  if (closeBaseline) {
    const last = coords.at(-1)!;
    parts.push(`L ${last.x.toFixed(1)} ${BASELINE_Y.toFixed(1)} L ${first.x.toFixed(1)} ${BASELINE_Y.toFixed(1)} Z`);
  }
  return parts.join(' ');
}

function buildChartPoints(
  series: readonly UsageBucketPoint[],
  values: readonly number[],
  secondaryValues: readonly number[],
  viewW: number,
  plotW: number,
  scaleY: (v: number) => number,
): readonly ChartPoint[] {
  const n = series.length;
  const stepX = n <= 1 ? 0 : plotW / (n - 1);
  return series.map((point, index) => {
    const x = n <= 1 ? PAD_LEFT + plotW / 2 : PAD_LEFT + index * stepX;
    const val = values[index] ?? 0;
    const secVal = secondaryValues[index] ?? 0;
    return {
      index,
      point,
      x,
      y: scaleY(val),
      secondaryY: scaleY(secVal),
      centerPct: (x / viewW) * 100,
      value: val,
      active: point.turns > 0,
    };
  });
}

export function computeChartGeometry(
  series: readonly UsageBucketPoint[],
  mode: UsageChartMode,
  useLog: boolean,
  hostWidth: number,
): ChartGeometry {
  const viewW = Math.max(360, Math.min(1600, Math.round(hostWidth > 0 ? hostWidth : 920)));
  const plotW = viewW - PAD_LEFT - PAD_RIGHT;
  const values = series.map((p) => (p.turns > 0 ? (mode === 'cost' ? p.cost_usd : p.total_tokens) : 0));
  const secondaryValues = series.map((p) => (p.turns > 0 ? p.cache_read_tokens : 0));
  const maxVal = Math.max(0, ...values);
  const activeCount = series.filter((p) => p.turns > 0).length;
  const totalVal = values.reduce((a, b) => a + b, 0);
  const avgValue = activeCount >= 2 && totalVal > 0 ? totalVal / activeCount : null;
  const { ticks, scaleY } = buildTicks(maxVal, useLog);
  const points = buildChartPoints(series, values, secondaryValues, viewW, plotW, scaleY);
  const primaryCoords = points.map((p) => ({ x: p.x, y: p.y }));
  const secondaryCoords = points.map((p) => ({ x: p.x, y: p.secondaryY }));
  const hasAny = maxVal > 0;
  return {
    viewW,
    viewH: VIEW_H,
    padLeft: PAD_LEFT,
    padRight: PAD_RIGHT,
    padTop: PAD_TOP,
    padBottom: PAD_BOTTOM,
    plotW,
    plotH: PLOT_H,
    baselineY: BASELINE_Y,
    ticks,
    xTickIndices: pickXTickIndices(series.length, viewW),
    points,
    linePath: hasAny ? buildSplinePath(primaryCoords, false) : '',
    areaPath: hasAny ? buildSplinePath(primaryCoords, true) : '',
    secondaryAreaPath: hasAny && mode === 'tokens' ? buildSplinePath(secondaryCoords, true) : '',
    avgValue,
    avgY: avgValue === null ? null : scaleY(avgValue),
  };
}

/** O(1) nearest bucket lookup for silky pointer-move scrubbing across the entire chart width. */
export function nearestPointIndex(offsetX: number, rectW: number, geom: ChartGeometry): number | null {
  const n = geom.points.length;
  if (n === 0 || rectW <= 0) return null;
  if (n === 1) return 0;
  const svgX = (offsetX / rectW) * geom.viewW;
  const norm = (svgX - geom.padLeft) / geom.plotW;
  const clamped = Math.max(0, Math.min(1, norm));
  return Math.round(clamped * (n - 1));
}

/** Keyboard navigation step for chart bucket focus (ArrowLeft/ArrowRight/Home/End/Escape). */
export function stepChartIndex(current: number | null, length: number, key: string): number | null | undefined {
  if (length <= 0) return undefined;
  const last = length - 1;
  if (key === 'ArrowLeft') return current === null ? last : Math.max(0, current - 1);
  if (key === 'ArrowRight') return current === null ? 0 : Math.min(last, current + 1);
  if (key === 'Home') return 0;
  if (key === 'End') return last;
  if (key === 'Escape') return null;
  return undefined;
}

export function computeTokenMix(totals: UsageTotals): readonly TokenMixPart[] {
  const sum =
    totals.cache_read_tokens + totals.cache_write_tokens + totals.uncached_input_tokens + totals.output_tokens;
  const pct = (tokens: number): number => (sum > 0 ? (tokens / sum) * 100 : 0);
  return [
    { part: 'cache-read', label: 'Cache read', tokens: totals.cache_read_tokens, pct: pct(totals.cache_read_tokens) },
    {
      part: 'cache-write',
      label: 'Cache write',
      tokens: totals.cache_write_tokens,
      pct: pct(totals.cache_write_tokens),
    },
    {
      part: 'uncached',
      label: 'Uncached',
      tokens: totals.uncached_input_tokens,
      pct: pct(totals.uncached_input_tokens),
    },
    { part: 'output', label: 'Output', tokens: totals.output_tokens, pct: pct(totals.output_tokens) },
  ];
}
