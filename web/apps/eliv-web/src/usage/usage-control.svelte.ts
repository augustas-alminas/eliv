/* oxlint-disable prefer-readonly-parameter-types -- control coordinates live WorkbenchStore and Toaster */
import type { Segment, Toaster } from 'veil-ui';
import type {
  ModelPrice,
  ModelUsageSummary,
  PricingCatalogEntry,
  UsageChartMode,
  UsageConfig,
  UsageConfigPatch,
  UsageRange,
  UsageSourceFilter,
  UsageSummaryResponse,
  WorkbenchStore,
} from '$core';

export type { UsageChartMode };

export const CHART_MODE_SEGMENTS: readonly Segment[] = [
  { value: 'cost', label: 'Cost' },
  { value: 'tokens', label: 'Tokens' },
];

export const RANGE_SEGMENTS: readonly Segment[] = [
  { value: '24h', label: '24h' },
  { value: '7d', label: '7d' },
  { value: '30d', label: '30d' },
  { value: '90d', label: '90d' },
  { value: 'all', label: 'All' },
];

export const RETENTION_OPTIONS = [
  { value: 'unlimited', label: 'Unlimited (recommended)' },
  { value: '365', label: '365 days' },
  { value: '92', label: '92 days' },
  { value: '30', label: '30 days' },
] as const;

export class UsageControl {
  mode = $state<UsageChartMode>('cost');
  range = $state<UsageRange>('30d');
  source = $state<UsageSourceFilter>('all');
  profileFilter = $state<string>('');

  summary = $state.raw<UsageSummaryResponse | null>(null);
  config = $state.raw<UsageConfig | null>(null);
  catalog = $state.raw<readonly PricingCatalogEntry[]>([]);
  loading = $state(false);
  fetching = $state(false);
  refreshing = $state(false);
  saving = $state(false);
  error = $state<string | null>(null);

  accessDialogOpen = $state(false);
  shareDialogOpen = $state(false);
  pricingTarget = $state<ModelUsageSummary | null>(null);

  #loadSeq = 0;
  #cacheRev = -1;
  #autoRefreshed = false;
  #summaryCache = new Map<string, UsageSummaryResponse>();

  #cacheKey(): string {
    return `${this.range}|${this.source}|${this.profileFilter}`;
  }

  #syncCacheRevision(rev: number): void {
    if (this.#cacheRev !== rev) {
      this.#cacheRev = rev;
      this.#summaryCache.clear();
    }
  }

  async loadAll(store: WorkbenchStore, force = false): Promise<void> {
    this.#syncCacheRevision(store.usageRevision);
    const key = this.#cacheKey();
    if (!force && this.config !== null) {
      const cached = this.#summaryCache.get(key);
      if (cached !== undefined && !cached.indexer.indexing) {
        this.#loadSeq++;
        this.fetching = false;
        this.summary = cached;
        this.error = null;
        return;
      }
    }

    const seq = ++this.#loadSeq;
    const silent = this.summary !== null;
    if (!silent) this.loading = true;
    this.fetching = true;
    this.error = null;
    try {
      const needConfig = this.config === null || force;
      const needCatalog = this.catalog.length === 0;
      const [summary, config, catalog] = await Promise.all([
        store.api.usage.summary({
          range: this.range,
          source: this.source,
          profile: this.profileFilter === '' ? null : this.profileFilter,
        }),
        needConfig ? store.api.usage.getConfig() : Promise.resolve(this.config),
        needCatalog ? store.api.usage.pricingCatalog() : Promise.resolve(this.catalog),
      ]);
      if (seq !== this.#loadSeq) return;
      this.summary = summary;
      if (config !== null) this.config = config;
      this.catalog = catalog;
      if (!summary.indexer.indexing) {
        this.#summaryCache.set(key, summary);
        this.#maybeAutoRefresh(store, summary, config ?? this.config);
      }
    } catch (err) {
      if (seq !== this.#loadSeq) return;
      this.error = err instanceof Error ? err.message : 'Could not load usage metrics';
    } finally {
      if (seq === this.#loadSeq) {
        this.loading = false;
        this.fetching = false;
      }
    }
  }

  #maybeAutoRefresh(store: WorkbenchStore, summary: UsageSummaryResponse, config: UsageConfig | null): void {
    if (this.#autoRefreshed) return;
    const hasExternal = Object.values(config?.external_log_access ?? {}).some(Boolean);
    if (!hasExternal) return;
    const last = summary.indexer.last_scanned_at ?? 0;
    if (Date.now() - last < 60_000) {
      this.#autoRefreshed = true;
      return;
    }
    this.#autoRefreshed = true;
    void store.api.usage.refresh().catch(() => {});
  }

  async refresh(store: WorkbenchStore, toaster: Toaster): Promise<void> {
    if (this.refreshing) return;
    this.refreshing = true;
    this.#summaryCache.clear();
    try {
      await store.api.usage.refresh();
      await this.loadAll(store, true);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Refresh failed');
    } finally {
      this.refreshing = false;
    }
  }

  async saveAccess(
    store: WorkbenchStore,
    externalAccess: Readonly<Record<string, boolean>>,
    retentionDays: number | null,
    toaster: Toaster,
  ): Promise<void> {
    this.saving = true;
    try {
      this.config = await store.api.usage.patchConfig({
        external_log_access: externalAccess,
        retention_days: retentionDays,
      });
      if (Object.values(externalAccess).some(Boolean)) {
        this.source = 'all';
      }
      this.accessDialogOpen = false;
      this.#summaryCache.clear();
      await this.loadAll(store, true);
      toaster.show('Usage settings updated');
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Could not save usage settings');
    } finally {
      this.saving = false;
    }
  }

  async saveModelPricing(
    store: WorkbenchStore,
    model: string,
    opts: { readonly price?: ModelPrice | null; readonly alias?: string | null },
    toaster: Toaster,
  ): Promise<void> {
    this.saving = true;
    try {
      const patch: UsageConfigPatch = {
        ...(opts.price === undefined ? {} : { custom_prices: { [model]: opts.price } }),
        ...(opts.alias === undefined ? {} : { model_aliases: { [model]: opts.alias } }),
      };
      this.config = await store.api.usage.patchConfig(patch);
      this.pricingTarget = null;
      this.#summaryCache.clear();
      await this.loadAll(store, true);
      toaster.show(`Updated pricing for ${model}`);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Could not update model pricing');
    } finally {
      this.saving = false;
    }
  }

  toggleProfileFilter(name: string): void {
    this.profileFilter = this.profileFilter === name ? '' : name;
  }

  toggleSource(): void {
    this.source = this.source === 'all' ? 'eliv' : 'all';
  }
}
