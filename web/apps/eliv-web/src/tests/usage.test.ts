import { describe, expect, it } from 'vitest';
import {
  buildUsageShareSvg,
  buildUsageShareText,
  computeChartGeometry,
  computeTokenMix,
  costSourceLabel,
  defaultConfigDirHint,
  formatCachePercent,
  formatCompactTokens,
  formatUsd,
  formatUsdAxis,
  isShorteningRetention,
  nearestPointIndex,
  parseRetentionPreset,
  parseUsageRate,
  retentionPresetValue,
  stepChartIndex,
  type ProfilePublic,
  type UsageBucketPoint,
  type UsageSummaryResponse,
  type UsageTotals,
} from '$core';

function makeProfile(overrides: Partial<ProfilePublic> & { readonly name: string }): ProfilePublic {
  return {
    label: overrides.name,
    harness: 'claude',
    binary: overrides.name,
    available: true,
    hook_mode: 'ephemeral_cli',
    supports_import: true,
    supports_usage: true,
    supports_delegation: true,
    allow_delegation: false,
    model: null,
    effort: null,
    ...overrides,
  };
}

function makeTotals(overrides: Partial<UsageTotals> = {}): UsageTotals {
  return {
    uncached_input_tokens: 2_000_000,
    cache_read_tokens: 18_000_000,
    cache_write_5m_tokens: 700_000,
    cache_write_1h_tokens: 300_000,
    cache_write_tokens: 1_000_000,
    output_tokens: 500_000,
    total_tokens: 21_500_000,
    cost_usd: 42.35,
    cache_savings_usd: 112.4,
    cache_hit_rate: 0.857,
    unpriced_tokens: 0,
    unpriced_turns: 0,
    sessions: 14,
    turns: 210,
    active_days: 9,
    ...overrides,
  };
}

function makeSummary(overrides: Partial<UsageSummaryResponse> = {}): UsageSummaryResponse {
  return {
    range: '30d',
    source: 'all',
    profile: null,
    granularity: 'day',
    totals: makeTotals(),
    series: [],
    profiles: [
      {
        profile_name: 'claude',
        label: 'Claude',
        harness: 'claude',
        totals: makeTotals({ total_tokens: 17_650_000, cost_usd: 34.1 }),
        models_count: 2,
      },
    ],
    models: [],
    top_sessions: [],
    unpriced_models: [],
    indexer: {
      indexing: false,
      pending_files: 0,
      indexed_files: 12,
      last_scanned_at: 1_700_000_000_000,
    },
    ...overrides,
  };
}

describe('usage currency and token formatting', () => {
  it('formats USD values and chart axis labels cleanly across scales', () => {
    expect(formatUsd(0)).toBe('$0.00');
    expect(formatUsd(-1)).toBe('$0.00');
    expect(formatUsd(0.004)).toBe('<$0.01');
    expect(formatUsd(12.345)).toBe('$12.35');
    expect(formatUsd(1450)).toBe('$1.45K');
    expect(formatUsd(125_400)).toBe('$125.4K');

    expect(formatUsdAxis(0)).toBe('$0');
    expect(formatUsdAxis(0.42)).toBe('$0.42');
    expect(formatUsdAxis(12)).toBe('$12');
    expect(formatUsdAxis(12.5)).toBe('$12.5');
    expect(formatUsdAxis(420)).toBe('$420');
    expect(formatUsdAxis(1800)).toBe('$1.8K');
  });

  it('formats compact token counts and cache hit rates', () => {
    expect(formatCompactTokens(0)).toBe('0');
    expect(formatCompactTokens(950)).toBe('950');
    expect(formatCompactTokens(14_200)).toBe('14.2K');
    expect(formatCompactTokens(250_000)).toBe('250K');
    expect(formatCompactTokens(3_450_000)).toBe('3.45M');
    expect(formatCompactTokens(145_000_000)).toBe('145.0M');
    expect(formatCompactTokens(2_340_000_000)).toBe('2.34B');

    expect(formatCachePercent(0)).toBe('0%');
    expect(formatCachePercent(0.8423)).toBe('84.2%');
    expect(formatCachePercent(0.9999)).toBe('100%');
    expect(formatCachePercent(1.2)).toBe('100%');
  });
});

describe('usage defaults and config helpers', () => {
  it('maps cost sources, retention presets, and profile defaults', () => {
    expect(costSourceLabel('custom')).toBe('Custom');
    expect(costSourceLabel('recorded')).toBe('Recorded');
    expect(costSourceLabel('catalog')).toBe('Catalog');
    expect(costSourceLabel('unpriced')).toBe('Unpriced');

    expect(retentionPresetValue(null)).toBe('unlimited');
    expect(retentionPresetValue()).toBe('unlimited');
    expect(retentionPresetValue(92)).toBe('92');
    expect(parseRetentionPreset('unlimited')).toBeNull();
    expect(parseRetentionPreset('365')).toBe(365);
    expect(parseRetentionPreset('0')).toBeNull();

    const profiles = [
      makeProfile({ name: 'claude', harness: 'claude' }),
      makeProfile({ name: 'agy', harness: 'agy' }),
      makeProfile({ name: 'pi', harness: 'pi', config_dir: 'D:\\custom\\pi' }),
      makeProfile({ name: 'shell', harness: 'shell', supports_usage: false }),
    ];
    expect(defaultConfigDirHint(profiles[0]!)).toBe('~/.claude');
    expect(defaultConfigDirHint(profiles[1]!)).toBe('~/.gemini/antigravity-cli');
    expect(defaultConfigDirHint(profiles[2]!)).toBe('D:\\custom\\pi');
    expect(defaultConfigDirHint(profiles[3]!)).toBe('');
  });
});

describe('usage share exports', () => {
  it('builds plain text summary and escapes XML entities in downloadable SVG', () => {
    const summary = makeSummary();
    const text = buildUsageShareText(summary);
    expect(text).toContain('ELIV Usage · Last 30 days (All profiles)');
    expect(text).toContain('$42.35');
    expect(text).toContain('85.7%');
    expect(text).toContain('Claude $34.10 (17.65M)');

    const svg = buildUsageShareSvg(summary, 'Work <Claude & Pi>');
    expect(svg.startsWith('<svg xmlns="http://www.w3.org/2000/svg"')).toBe(true);
    expect(svg).toContain('Work &lt;Claude &amp; Pi&gt;');
    expect(svg).toContain('$42.35');
    expect(svg).toContain('+$112.40');
    expect(svg.endsWith('</svg>')).toBe(true);
  });
});

function makeBucket(
  overrides: Partial<UsageBucketPoint> & { readonly key: string; readonly label: string },
): UsageBucketPoint {
  return {
    is_current: false,
    uncached_input_tokens: 1000,
    cache_read_tokens: 9000,
    cache_write_tokens: 500,
    output_tokens: 500,
    total_tokens: 11_000,
    cache_hit_rate: 0.857,
    cost_usd: 1.5,
    cache_savings_usd: 4.2,
    unpriced_tokens: 0,
    turns: 3,
    ...overrides,
  };
}

describe('usage rate parsing and retention guard', () => {
  it('parses decimal and numeric rates while rejecting blank, negative, or oversized inputs', () => {
    expect(parseUsageRate('0')).toBe(0);
    expect(parseUsageRate('0.016')).toBe(0.016);
    expect(parseUsageRate(' 12.5 ')).toBe(12.5);
    expect(parseUsageRate(4.25)).toBe(4.25);
    expect(parseUsageRate('')).toBeNull();
    expect(parseUsageRate('   ')).toBeNull();
    expect(parseUsageRate(null)).toBeNull();
    expect(parseUsageRate()).toBeNull();
    expect(parseUsageRate('-1')).toBeNull();
    expect(parseUsageRate('10001')).toBeNull();
    expect(parseUsageRate('abc')).toBeNull();

    expect(isShorteningRetention(null, 92)).toBe(true);
    expect(isShorteningRetention(undefined, 30)).toBe(true);
    expect(isShorteningRetention(365, 92)).toBe(true);
    expect(isShorteningRetention(92, 92)).toBe(false);
    expect(isShorteningRetention(92, 365)).toBe(false);
    expect(isShorteningRetention(92, null)).toBe(false);
  });
});

describe('usage chart geometry', () => {
  it('computes empty, single-point, linear, and log scales within plot bounds', () => {
    const empty = computeChartGeometry([], 'cost', false, 900);
    expect(empty.points).toHaveLength(0);
    expect(empty.linePath).toBe('');
    expect(empty.avgValue).toBeNull();

    const single = computeChartGeometry(
      [makeBucket({ key: 'd1', label: 'Dec 10', cost_usd: 5.5 })],
      'cost',
      false,
      800,
    );
    expect(single.points).toHaveLength(1);
    expect(single.ticks.at(-1)?.value).toBe(6);

    const spiky = [
      makeBucket({ key: 'd1', label: 'Dec 6', cost_usd: 0, turns: 0, total_tokens: 0, cache_read_tokens: 0 }),
      makeBucket({ key: 'd2', label: 'Dec 7', cost_usd: 1200, total_tokens: 1e9, cache_read_tokens: 9e8 }),
      makeBucket({ key: 'd3', label: 'Dec 8', cost_usd: 0, turns: 0, total_tokens: 0, cache_read_tokens: 0 }),
      makeBucket({ key: 'd4', label: 'Dec 9', cost_usd: 200, total_tokens: 2e8, cache_read_tokens: 1e8 }),
    ];
    const lin = computeChartGeometry(spiky, 'cost', false, 1000);
    expect(lin.avgValue).toBe(700);
    expect(lin.linePath.startsWith('M ')).toBe(true);
    expect(lin.areaPath.endsWith(' Z')).toBe(true);
    expect(lin.secondaryAreaPath).toBe('');
    for (const pt of lin.points) {
      expect(pt.y).toBeGreaterThanOrEqual(lin.padTop);
      expect(pt.y).toBeLessThanOrEqual(lin.baselineY);
    }

    const tokLog = computeChartGeometry(spiky, 'tokens', true, 1000);
    expect(tokLog.secondaryAreaPath.endsWith(' Z')).toBe(true);
    expect(tokLog.ticks[0]?.value).toBe(0);
    expect(tokLog.ticks.at(-1)?.value).toBeGreaterThanOrEqual(1e9);
  });
});

describe('usage chart hit-testing, keyboard focus, and token mix', () => {
  it('clamps pointer lookups, steps keyboard focus, and sums token mix percentages', () => {
    const series = [
      makeBucket({ key: 'd1', label: 'Dec 6', cost_usd: 10 }),
      makeBucket({ key: 'd2', label: 'Dec 7', cost_usd: 20 }),
      makeBucket({ key: 'd3', label: 'Dec 8', cost_usd: 30 }),
      makeBucket({ key: 'd4', label: 'Dec 9', cost_usd: 40 }),
    ];
    const geom = computeChartGeometry(series, 'cost', false, 1000);
    expect(nearestPointIndex(0, 1000, geom)).toBe(0);
    expect(nearestPointIndex(1000, 1000, geom)).toBe(3);
    expect(nearestPointIndex(500, 0, geom)).toBeNull();

    expect(stepChartIndex(null, 4, 'ArrowLeft')).toBe(3);
    expect(stepChartIndex(null, 4, 'ArrowRight')).toBe(0);
    expect(stepChartIndex(2, 4, 'ArrowLeft')).toBe(1);
    expect(stepChartIndex(2, 4, 'Home')).toBe(0);
    expect(stepChartIndex(2, 4, 'End')).toBe(3);
    expect(stepChartIndex(2, 4, 'Escape')).toBeNull();
    expect(stepChartIndex(2, 4, 'Tab')).toBeUndefined();

    const mix = computeTokenMix(makeTotals());
    const pctSum = mix.reduce((acc, part) => acc + part.pct, 0);
    expect(pctSum).toBeCloseTo(100, 5);
  });
});
