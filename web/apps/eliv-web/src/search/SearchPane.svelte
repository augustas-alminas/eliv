<script lang="ts">
  import { Button, Empty, Search, Time } from 'veil-ui';
  import {
    HarnessMark,
    isSearchable,
    SEARCH_KIND_LABEL,
    SEARCH_MAX_SESSIONS,
    SEARCH_MIN_CHARS,
    searchSummary,
    useWorkbench,
    type SearchSessionResult,
    type SessionView,
  } from '$core';
  import './search.css';

  const store = useWorkbench();
  const search = store.search;
  let field = $state<HTMLInputElement>();

  $effect(() => {
    field?.focus();
  });

  // A result whose session was deleted since the query ran has nothing to open.
  const rows = $derived.by(() => {
    const out: { readonly result: SearchSessionResult; readonly session: SessionView }[] = [];
    for (const result of search.response?.results ?? []) {
      const session = store.sessionById.get(result.session_id);
      if (session !== undefined) out.push({ result, session });
    }
    return out;
  });
  const searchable = $derived(isSearchable(search.query));
  const response = $derived(searchable ? search.response : null);
  const hiddenSessions = $derived(response === null ? 0 : response.total_sessions - response.results.length);

  function openHit(sessionId: string, line: number): void {
    search.anchor = { sessionId, line };
    store.selectSession(sessionId);
    store.setSessionMode('transcript');
  }
</script>

<div class="eliv-search">
  <div class="eliv-search-scroll">
    <div class="eliv-search-wrap">
      <Search
        bind:value={() => search.query, (value) => search.setQuery(store.api, value)}
        bind:element={field}
        label="Search transcripts"
        placeholder="Search what was said in any session…"
        onkeydown={(event) => {
          if (event.key === 'Enter') void search.run(store.api);
        }}
      />

      {#if response !== null}
        <div class="eliv-search-summary" aria-live="polite">
          <span>{searchSummary(response)}</span>
          {#if response.indexing > 0}
            <span>· {response.indexing} {response.indexing === 1 ? 'session' : 'sessions'} still to index</span>
          {/if}
        </div>
      {/if}

      {#if search.error !== null}
        <Empty icon="alert" title="Search failed" compact>{search.error}</Empty>
      {:else if !searchable}
        <Empty icon="search" title="Search every session's transcript" compact>
          Prompts, replies, compaction summaries and the commands and paths tools were given, settled sessions included.
          Type at least {SEARCH_MIN_CHARS} characters; several words must all appear close together.
        </Empty>
      {:else if response !== null && rows.length === 0 && !search.loading}
        <Empty icon="search" title="No transcript matches" compact>
          {response.indexing > 0
            ? 'Sessions are still being indexed; try again in a moment.'
            : 'Any part of a word, path or command works, in any letter case.'}
        </Empty>
      {:else}
        <div class="eliv-search-list" data-loading={search.loading ? '' : undefined}>
          {#each rows as { result, session } (session.id)}
            <section class="eliv-search-group" aria-label={session.title}>
              <button class="eliv-search-head" type="button" onclick={() => store.selectSession(session.id)}>
                <HarnessMark
                  harness={session.harness}
                  size="sm"
                  badge={store.profileBadges.get(session.profile_name)}
                />
                <span class="eliv-search-title">{session.title}</span>
                <span class="eliv-search-meta">
                  {store.projectById.get(session.project_id)?.name ?? session.project_id}
                  {#if session.status === 'settled'}· Settled{/if}
                  · <Time value={session.last_activity_at} mode="relative" tip={false} />
                </span>
                <span class="eliv-search-count">{result.hits} {result.hits === 1 ? 'match' : 'matches'}</span>
              </button>
              {#each result.matches as match, index (index)}
                <button class="eliv-search-hit" type="button" onclick={() => openHit(session.id, match.line)}>
                  <span class="eliv-search-kind" data-kind={match.kind}>{SEARCH_KIND_LABEL[match.kind]}</span>
                  <span class="eliv-search-text">{match.before}<mark>{match.hit}</mark>{match.after}</span>
                  {#if match.timestamp !== null}
                    <span class="eliv-search-when"><Time value={match.timestamp} mode="relative" tip={false} /></span>
                  {/if}
                </button>
              {/each}
            </section>
          {/each}
        </div>
        {#if response !== null && hiddenSessions > 0}
          <div class="eliv-search-more">
            {#if response.results.length < SEARCH_MAX_SESSIONS}
              <Button variant="secondary" size="sm" busy={search.loading} onclick={() => search.showMore(store.api)}>
                Show more sessions ({hiddenSessions} remaining)
              </Button>
            {:else}
              <span>{hiddenSessions} more sessions match. Add a word to narrow the search.</span>
            {/if}
          </div>
        {/if}
      {/if}
    </div>
  </div>
</div>
