/* oxlint-disable prefer-readonly-parameter-types -- drives debounced transcript search requests */
import type { TranscriptDocument } from './types';

/** One match: where it is in the transcript and the text around it. */
export interface SearchHit {
  readonly line: number;
  readonly kind: 'user' | 'assistant' | 'tool' | 'summary';
  readonly timestamp: string | null;
  readonly before: string;
  readonly hit: string;
  readonly after: string;
}

export interface SearchSessionResult {
  readonly session_id: string;
  readonly hits: number;
  readonly matches: readonly SearchHit[];
}

export interface SearchResponse {
  /** Empty when nothing typed is long enough to search for. */
  readonly terms: readonly string[];
  readonly total_hits: number;
  readonly total_sessions: number;
  /** More rows matched than were read: the totals are a lower bound. */
  readonly truncated: boolean;
  /** Sessions the daemon has yet to index. */
  readonly indexing: number;
  readonly results: readonly SearchSessionResult[];
}

/** The window of a transcript to load; `around_line` opens it at a search hit. */
export interface TranscriptWindow {
  readonly limit?: number;
  readonly before?: number;
  readonly after?: number;
  readonly around_line?: number;
}

/** A transcript window opened at a line: `anchor_index` is that line's item in the whole transcript. */
export type AnchoredTranscript = TranscriptDocument & { readonly anchor_index?: number };

/** The one daemon call the store makes (`ApiClient` provides it). */
export interface SearchApi {
  searchTranscripts(query: string, limit: number): Promise<SearchResponse>;
}

/** A hit the Transcript view should open at, once. */
export interface TranscriptAnchor {
  readonly sessionId: string;
  readonly line: number;
}

/** The shortest term the daemon's trigram index can match. */
export const SEARCH_MIN_CHARS = 3;
export const SEARCH_PAGE = 30;
/** The most sessions the daemon returns for one query. */
export const SEARCH_MAX_SESSIONS = 100;
const DEBOUNCE_MS = 180;

/** Whether a query holds a term long enough to search for. */
export function isSearchable(query: string): boolean {
  return query.split(/\s+/u).some((term) => term.replaceAll('"', '').length >= SEARCH_MIN_CHARS);
}

export const SEARCH_KIND_LABEL: Readonly<Record<SearchHit['kind'], string>> = {
  user: 'You',
  assistant: 'Agent',
  tool: 'Tool',
  summary: 'Summary',
};

/** `12 matches in 3 sessions`, with `+` when the daemon stopped counting. */
export function searchSummary(response: SearchResponse): string {
  const plus = response.truncated ? '+' : '';
  const hits = `${response.total_hits.toLocaleString()}${plus} ${response.total_hits === 1 ? 'match' : 'matches'}`;
  const sessions = `${response.total_sessions.toLocaleString()} ${response.total_sessions === 1 ? 'session' : 'sessions'}`;
  return `${hits} in ${sessions}`;
}

export class SearchStore {
  query = $state('');
  response = $state<SearchResponse | null>(null);
  loading = $state(false);
  error = $state<string | null>(null);
  limit = $state(SEARCH_PAGE);
  anchor = $state<TranscriptAnchor | null>(null);
  #seq = 0;
  #timer: ReturnType<typeof setTimeout> | undefined;

  /** Sets the query and searches once typing pauses. */
  setQuery(api: SearchApi, query: string): void {
    this.query = query;
    this.limit = SEARCH_PAGE;
    clearTimeout(this.#timer);
    if (!isSearchable(query)) {
      this.#seq += 1;
      this.response = null;
      this.loading = false;
      this.error = null;
      return;
    }
    this.loading = true;
    this.#timer = setTimeout(() => void this.run(api), DEBOUNCE_MS);
  }

  showMore(api: SearchApi): void {
    this.limit = Math.min(SEARCH_MAX_SESSIONS, this.limit + SEARCH_PAGE);
    void this.run(api);
  }

  /** Searches now; a slower earlier request never overwrites a later one. */
  async run(api: SearchApi): Promise<void> {
    clearTimeout(this.#timer);
    if (!isSearchable(this.query)) return;
    this.#seq += 1;
    const seq = this.#seq;
    this.loading = true;
    try {
      const response = await api.searchTranscripts(this.query, this.limit);
      if (seq !== this.#seq) return;
      this.response = response;
      this.error = null;
    } catch (err) {
      if (seq !== this.#seq) return;
      this.error = err instanceof Error ? err.message : 'Search failed';
    } finally {
      if (seq === this.#seq) this.loading = false;
    }
  }
}
