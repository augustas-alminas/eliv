import { requestJson } from './api-transport';
import type {
  PricingCatalogEntry,
  SessionUsageSummary,
  UsageConfig,
  UsageConfigPatch,
  UsageRefreshResponse,
  UsageSummaryQuery,
  UsageSummaryResponse,
} from './usage-types';

/** HTTP client slice for local token usage, pricing catalog, and per-session usage endpoints. */
export class UsageApi {
  readonly #baseUrl: string;

  constructor(baseUrl: string) {
    this.#baseUrl = baseUrl;
  }

  summary(query: UsageSummaryQuery): Promise<UsageSummaryResponse> {
    const params = new URLSearchParams({ range: query.range, source: query.source });
    if (query.profile !== undefined && query.profile !== null && query.profile !== '') {
      params.set('profile', query.profile);
    }
    const tz = query.tzOffsetMins ?? -new Date().getTimezoneOffset();
    params.set('tz_offset_mins', String(Math.round(tz)));
    return requestJson<UsageSummaryResponse>(this.#baseUrl, `/api/usage/summary?${params.toString()}`);
  }

  getConfig(): Promise<UsageConfig> {
    return requestJson<UsageConfig>(this.#baseUrl, '/api/usage/config');
  }

  patchConfig(patch: UsageConfigPatch): Promise<UsageConfig> {
    return requestJson<UsageConfig>(this.#baseUrl, '/api/usage/config', {
      method: 'PATCH',
      body: JSON.stringify(patch),
    });
  }

  refresh(): Promise<UsageRefreshResponse> {
    return requestJson<UsageRefreshResponse>(this.#baseUrl, '/api/usage/refresh', { method: 'POST' });
  }

  pricingCatalog(): Promise<readonly PricingCatalogEntry[]> {
    return requestJson<readonly PricingCatalogEntry[]>(this.#baseUrl, '/api/usage/pricing-catalog');
  }

  sessionUsage(sessionId: string): Promise<SessionUsageSummary> {
    return requestJson<SessionUsageSummary>(this.#baseUrl, `/api/sessions/${encodeURIComponent(sessionId)}/usage`);
  }
}
