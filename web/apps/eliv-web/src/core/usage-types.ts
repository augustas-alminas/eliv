import type { HarnessKind } from './types';

export type UsageRange = '24h' | '7d' | '30d' | '90d' | 'all';
export type UsageChartMode = 'cost' | 'tokens';
export type UsageSource = 'eliv' | 'external';
export type UsageSourceFilter = 'all' | 'eliv' | 'external';
export type CostSource = 'custom' | 'recorded' | 'catalog' | 'unpriced';

export interface ModelPrice {
  readonly input_per_mtok: number;
  readonly output_per_mtok: number;
  readonly cache_read_per_mtok: number;
  readonly cache_write_5m_per_mtok: number;
  readonly cache_write_1h_per_mtok: number;
}

export interface PricingCatalogEntry {
  readonly id: string;
  readonly label: string;
  readonly family: string;
  readonly price: ModelPrice;
}

export interface UsageConfig {
  readonly retention_days?: number | null;
  readonly external_log_access: Readonly<Record<string, boolean>>;
  readonly custom_prices: Readonly<Record<string, ModelPrice>>;
  readonly model_aliases: Readonly<Record<string, string>>;
}

export interface UsageConfigPatch {
  readonly retention_days?: number | null;
  readonly external_log_access?: Readonly<Record<string, boolean>>;
  readonly custom_prices?: Readonly<Record<string, ModelPrice | null>>;
  readonly model_aliases?: Readonly<Record<string, string | null>>;
}

export interface UsageTotals {
  readonly uncached_input_tokens: number;
  readonly cache_read_tokens: number;
  readonly cache_write_5m_tokens: number;
  readonly cache_write_1h_tokens: number;
  readonly cache_write_tokens: number;
  readonly output_tokens: number;
  readonly total_tokens: number;
  readonly cache_hit_rate: number;
  readonly cost_usd: number;
  readonly cache_savings_usd: number;
  readonly unpriced_tokens: number;
  readonly unpriced_turns: number;
  readonly turns: number;
  readonly sessions: number;
  readonly active_days: number;
}

export interface UsageBucketPoint {
  readonly key: string;
  readonly label: string;
  readonly is_current: boolean;
  readonly uncached_input_tokens: number;
  readonly cache_read_tokens: number;
  readonly cache_write_tokens: number;
  readonly output_tokens: number;
  readonly total_tokens: number;
  readonly cache_hit_rate: number;
  readonly cost_usd: number;
  readonly cache_savings_usd: number;
  readonly unpriced_tokens: number;
  readonly turns: number;
}

export interface ProfileUsageSummary {
  readonly profile_name: string;
  readonly label: string;
  readonly harness: HarnessKind;
  readonly badge?: string;
  readonly totals: UsageTotals;
  readonly models_count: number;
  readonly last_activity_at?: number | null;
}

export interface ModelUsageSummary {
  readonly model: string;
  readonly effective_model: string;
  readonly catalog_id?: string | null;
  readonly cost_source: CostSource;
  readonly provider_hint?: string | null;
  readonly harnesses: readonly HarnessKind[];
  readonly profiles: readonly string[];
  readonly totals: UsageTotals;
  readonly has_custom_price: boolean;
  readonly alias_target?: string | null;
  readonly active_price?: ModelPrice | null;
}

export interface SessionUsageRow {
  readonly session_key: string;
  readonly eliv_session_id?: string | null;
  readonly native_session_id?: string | null;
  readonly title: string;
  readonly profile_name: string;
  readonly harness: HarnessKind;
  readonly source: UsageSource;
  readonly primary_model: string;
  readonly last_activity_at: number;
  readonly totals: UsageTotals;
}

export interface UsageIndexerStatus {
  readonly indexing: boolean;
  readonly pending_files: number;
  readonly indexed_files: number;
  readonly last_scanned_at?: number | null;
}

export interface UsageSummaryResponse {
  readonly range: UsageRange;
  readonly source: UsageSourceFilter;
  readonly profile?: string | null;
  readonly granularity: 'hour' | 'day' | 'week';
  readonly totals: UsageTotals;
  readonly series: readonly UsageBucketPoint[];
  readonly profiles: readonly ProfileUsageSummary[];
  readonly models: readonly ModelUsageSummary[];
  readonly top_sessions: readonly SessionUsageRow[];
  readonly unpriced_models: readonly string[];
  readonly indexer: UsageIndexerStatus;
}

export interface UsageRefreshResponse {
  readonly queued: boolean;
  readonly indexer: UsageIndexerStatus;
}

export interface SessionUsageSummary {
  readonly session_id: string;
  readonly available: boolean;
  readonly primary_model?: string | null;
  readonly totals: UsageTotals;
  readonly models: readonly ModelUsageSummary[];
}

export interface UsageSummaryQuery {
  readonly range: UsageRange;
  readonly source: UsageSourceFilter;
  readonly profile?: string | null;
  readonly tzOffsetMins?: number;
}
