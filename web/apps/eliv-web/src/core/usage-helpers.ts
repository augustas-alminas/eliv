import type { ProfilePublic } from './profile-types';
import type { CostSource, UsageRange, UsageSummaryResponse } from './usage-types';

export const USAGE_RANGE_LABELS: Readonly<Record<UsageRange, string>> = {
  '24h': 'Last 24 hours',
  '7d': 'Last 7 days',
  '30d': 'Last 30 days',
  '90d': 'Last 90 days',
  all: 'All time',
};

export function formatUsd(amount: number): string {
  if (!Number.isFinite(amount) || amount <= 0) return '$0.00';
  if (amount < 0.01) return '<$0.01';
  if (amount < 1000) return `$${amount.toFixed(2)}`;
  if (amount < 100_000) return `$${(amount / 1000).toFixed(2)}K`;
  return `$${(amount / 1000).toFixed(1)}K`;
}

export function formatUsdAxis(amount: number): string {
  if (!Number.isFinite(amount) || amount <= 0) return '$0';
  if (amount < 1) return `$${amount.toFixed(2)}`;
  if (amount < 100) return `$${amount.toFixed(amount % 1 === 0 ? 0 : 1)}`;
  if (amount < 1000) return `$${Math.round(amount)}`;
  return `$${(amount / 1000).toFixed(1)}K`;
}

export function formatCompactTokens(count: number): string {
  if (!Number.isFinite(count) || count <= 0) return '0';
  if (count >= 1_000_000_000) return `${(count / 1_000_000_000).toFixed(2)}B`;
  if (count >= 1_000_000) return `${(count / 1_000_000).toFixed(count >= 100_000_000 ? 1 : 2)}M`;
  if (count >= 1_000) return `${(count / 1_000).toFixed(count >= 100_000 ? 0 : 1)}K`;
  return String(Math.round(count));
}

export function formatCachePercent(rate: number): string {
  if (!Number.isFinite(rate) || rate <= 0) return '0%';
  const pct = Math.min(100, rate * 100);
  return `${pct >= 99.95 ? '100' : pct.toFixed(1)}%`;
}

const COST_SOURCE_LABELS: Readonly<Record<CostSource, string>> = {
  custom: 'Custom',
  recorded: 'Recorded',
  catalog: 'Catalog',
  unpriced: 'Unpriced',
};

export function costSourceLabel(source: CostSource): string {
  return COST_SOURCE_LABELS[source];
}

export function retentionPresetValue(days?: number | null): string {
  if (days === null || days === undefined) return 'unlimited';
  return String(days);
}

export function parseRetentionPreset(value: string): number | null {
  const trimmed = value.trim();
  if (trimmed === 'unlimited' || trimmed === '') return null;
  const parsed = Math.trunc(Number(trimmed));
  return Number.isFinite(parsed) && parsed > 0 ? parsed : null;
}

/** True when switching from `prevDays` (`null` = unlimited) to `nextDays` will prune older history. */
export function isShorteningRetention(prevDays: number | null | undefined, nextDays: number | null): boolean {
  if (nextDays === null) return false;
  if (prevDays === null || prevDays === undefined) return true;
  return nextDays < prevDays;
}

/** Parses a USD-per-1M-tokens input (accepting string or number bindings; rejects empty/negative/NaN). */
export function parseUsageRate(raw?: string | number | null): number | null {
  if (raw === null || raw === undefined) return null;
  const text = typeof raw === 'number' ? String(raw) : raw.trim();
  if (text === '') return null;
  const parsed = Number(text);
  return Number.isFinite(parsed) && parsed >= 0 && parsed <= 10_000 ? parsed : null;
}

const DEFAULT_CONFIG_HINTS: Readonly<Record<ProfilePublic['harness'], string>> = {
  claude: '~/.claude',
  codex: '~/.codex',
  agy: '~/.gemini/antigravity-cli',
  pi: '~/.pi/agent',
  shell: '',
};

export function defaultConfigDirHint(profile: ProfilePublic): string {
  if (profile.config_dir !== undefined && profile.config_dir !== '') return profile.config_dir;
  return DEFAULT_CONFIG_HINTS[profile.harness];
}

/** Builds a clean plain-text snapshot ready to paste into chat, notes, or social posts. */
export function buildUsageShareText(summary: UsageSummaryResponse, profileLabel?: string): string {
  const scope = profileLabel ?? 'All profiles';
  const header = `ELIV Usage · ${USAGE_RANGE_LABELS[summary.range]} (${scope})`;
  const t = summary.totals;
  const lines = [
    header,
    `Est. API value: ${formatUsd(t.cost_usd)}${t.unpriced_tokens > 0 ? ` (+${formatCompactTokens(t.unpriced_tokens)} unpriced)` : ''}`,
    `Tokens: ${formatCompactTokens(t.total_tokens)} (${formatCompactTokens(t.uncached_input_tokens)} in · ${formatCompactTokens(t.cache_read_tokens)} cache read · ${formatCompactTokens(t.cache_write_tokens)} cache write · ${formatCompactTokens(t.output_tokens)} out)`,
    `Cache hit: ${formatCachePercent(t.cache_hit_rate)}${t.cache_savings_usd > 0 ? ` (${formatUsd(t.cache_savings_usd)} est. saved)` : ''}`,
    `Activity: ${String(t.sessions)} sessions · ${String(t.turns)} turns · ${String(t.active_days)} active days`,
  ];
  if (summary.profiles.length > 0 && profileLabel === undefined) {
    const parts = summary.profiles
      .slice(0, 5)
      .map((p) => `${p.label} ${formatUsd(p.totals.cost_usd)} (${formatCompactTokens(p.totals.total_tokens)})`);
    lines.push(`Profiles: ${parts.join(' | ')}`);
  }
  return lines.join('\n');
}

function escapeXml(raw: string): string {
  return raw.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');
}

/** Generates a self-contained dark Veil-styled SVG card for downloading/sharing stats. */
export function buildUsageShareSvg(summary: UsageSummaryResponse, profileLabel?: string): string {
  const t = summary.totals;
  const scope = escapeXml(profileLabel ?? 'All profiles');
  const period = escapeXml(USAGE_RANGE_LABELS[summary.range]);
  const topProfiles = summary.profiles.slice(0, 4);
  const maxTokens = Math.max(1, ...topProfiles.map((p) => p.totals.total_tokens));
  const bars = topProfiles
    .map((p, idx) => {
      const y = 248 + idx * 34;
      const w = Math.max(6, Math.round((p.totals.total_tokens / maxTokens) * 340));
      const color =
        p.harness === 'claude'
          ? '#d98a5f'
          : p.harness === 'codex'
            ? '#aa8fdf'
            : p.harness === 'agy'
              ? '#7ba7e8'
              : '#6cc29a';
      return [
        `<text x="32" y="${String(y)}" fill="#d0cdd5" font-size="13" font-weight="500">${escapeXml(p.label)}</text>`,
        `<rect x="160" y="${String(y - 10)}" width="340" height="8" rx="2" fill="#242228"/>`,
        `<rect x="160" y="${String(y - 10)}" width="${String(w)}" height="8" rx="2" fill="${color}"/>`,
        `<text x="608" y="${String(y)}" text-anchor="end" fill="#e9e6ee" font-size="12.5" font-family="monospace">${escapeXml(formatUsd(p.totals.cost_usd))} · ${escapeXml(formatCompactTokens(p.totals.total_tokens))}</text>`,
      ].join('');
    })
    .join('');
  const height = topProfiles.length > 0 ? 256 + topProfiles.length * 34 + 28 : 244;
  return [
    `<svg xmlns="http://www.w3.org/2000/svg" width="640" height="${String(height)}" viewBox="0 0 640 ${String(height)}">`,
    `<defs><linearGradient id="bg" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#24202c"/><stop offset="65%" stop-color="#18171c"/></linearGradient></defs>`,
    `<rect width="640" height="${String(height)}" rx="8" fill="url(#bg)" stroke="#504f54"/>`,
    `<g font-family="IBM Plex Sans, Segoe UI, system-ui, sans-serif">`,
    `<text x="32" y="40" fill="#ded2f6" font-size="12" font-weight="600" letter-spacing="1.2">ELIV · LOCAL USAGE SNAPSHOT</text>`,
    `<text x="608" y="40" text-anchor="end" fill="#a5a3ab" font-size="12">${period} · ${scope}</text>`,
    `<text x="32" y="76" fill="#a5a3ab" font-size="12">Est. API-equivalent value</text>`,
    `<text x="32" y="114" fill="#e9e6ee" font-size="38" font-weight="700">${escapeXml(formatUsd(t.cost_usd))}</text>`,
    `<text x="608" y="76" text-anchor="end" fill="#a5a3ab" font-size="12">Prompt cache savings</text>`,
    `<text x="608" y="112" text-anchor="end" fill="#a7e1ba" font-size="24" font-weight="600">+${escapeXml(formatUsd(t.cache_savings_usd))}</text>`,
    `<line x1="32" y1="140" x2="608" y2="140" stroke="#312f34"/>`,
    `<text x="32" y="166" fill="#a5a3ab" font-size="12">Total tokens</text>`,
    `<text x="32" y="190" fill="#e9e6ee" font-size="19" font-weight="600">${escapeXml(formatCompactTokens(t.total_tokens))}</text>`,
    `<text x="230" y="166" fill="#a5a3ab" font-size="12">Cache hit rate</text>`,
    `<text x="230" y="190" fill="#a7e1ba" font-size="19" font-weight="600">${escapeXml(formatCachePercent(t.cache_hit_rate))}</text>`,
    `<text x="430" y="166" fill="#a5a3ab" font-size="12">Sessions / Turns</text>`,
    `<text x="430" y="190" fill="#e9e6ee" font-size="19" font-weight="600">${String(t.sessions)} / ${String(t.turns)}</text>`,
    topProfiles.length > 0 ? `<line x1="32" y1="214" x2="608" y2="214" stroke="#312f34"/>${bars}` : '',
    `</g></svg>`,
  ].join('');
}
