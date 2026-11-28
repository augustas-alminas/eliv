import { describe, expect, it } from 'vitest';
import { isSearchable, SearchStore, searchSummary, type SearchResponse } from '$core';

function response(overrides: Partial<SearchResponse> = {}): SearchResponse {
  return {
    terms: ['limit'],
    total_hits: 3,
    total_sessions: 2,
    truncated: false,
    indexing: 0,
    results: [],
    ...overrides,
  };
}

describe('search queries', () => {
  it('need one term of three characters, quotes aside', () => {
    expect(isSearchable('ab')).toBe(false);
    expect(isSearchable('a b "c"')).toBe(false);
    expect(isSearchable('is useUploader')).toBe(true);
    expect(isSearchable('"chunk"')).toBe(true);
  });

  it('are summarised with a lower bound when the daemon stopped counting', () => {
    expect(searchSummary(response())).toBe('3 matches in 2 sessions');
    expect(searchSummary(response({ total_hits: 1, total_sessions: 1 }))).toBe('1 match in 1 session');
    expect(searchSummary(response({ total_hits: 20_000, total_sessions: 40, truncated: true }))).toMatch(
      /^20.000\+ matches in 40 sessions$/u,
    );
  });
});

describe('SearchStore', () => {
  it('keeps the answer to the latest query when an earlier one arrives late', async () => {
    const pending: { readonly query: string; readonly resolve: (r: SearchResponse) => void }[] = [];
    const api = {
      searchTranscripts: (query: string): Promise<SearchResponse> =>
        new Promise((resolve) => {
          pending.push({ query, resolve });
        }),
    };
    const store = new SearchStore();
    store.query = 'first';
    const first = store.run(api);
    store.query = 'second';
    const second = store.run(api);

    pending[1]?.resolve(response({ terms: ['second'] }));
    await second;
    pending[0]?.resolve(response({ terms: ['first'] }));
    await first;

    expect(pending.map((p) => p.query)).toEqual(['first', 'second']);
    expect(store.response?.terms).toEqual(['second']);
    expect(store.loading).toBe(false);
  });

  it('clears results without asking the daemon when the query is too short', () => {
    let calls = 0;
    const api = {
      searchTranscripts: (): Promise<SearchResponse> => {
        calls += 1;
        return Promise.resolve(response());
      },
    };
    const store = new SearchStore();
    store.response = response();
    store.setQuery(api, 'ab');
    expect(store.response).toBeNull();
    expect(store.loading).toBe(false);
    expect(calls).toBe(0);
  });
});

describe('SearchStore paging', () => {
  it('raises the session limit up to what the daemon returns', () => {
    const limits: number[] = [];
    const api = {
      searchTranscripts: (_query: string, limit: number): Promise<SearchResponse> => {
        limits.push(limit);
        return Promise.resolve(response());
      },
    };
    const store = new SearchStore();
    store.query = 'limit';
    for (let i = 0; i < 5; i += 1) store.showMore(api);
    expect(limits).toEqual([60, 90, 100, 100, 100]);
  });
});
