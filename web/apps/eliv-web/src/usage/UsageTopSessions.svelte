<script lang="ts">
  import { DataTable, Time, type Column, type SortState } from 'veil-ui';
  import {
    formatCachePercent,
    formatCompactTokens,
    formatUsd,
    HarnessMark,
    type SessionUsageRow,
  } from '$core';

  let {
    sessions,
    profileBadges,
    isSessionOpenable,
    onOpenSession,
  }: {
    sessions: readonly SessionUsageRow[];
    profileBadges: ReadonlyMap<string, string>;
    isSessionOpenable: (sessionId: string) => boolean;
    onOpenSession: (sessionId: string) => void;
  } = $props();

  let sort = $state<SortState | null>({ key: 'cost', direction: 'descending' });

  const columns: readonly Column<SessionUsageRow>[] = [
    { key: 'title', label: 'Session', sort: (a, b) => a.title.localeCompare(b.title) },
    { key: 'model', label: 'Model', hideNarrow: true },
    { key: 'tokens', label: 'Tokens', num: true, sort: (a, b) => a.totals.total_tokens - b.totals.total_tokens },
    { key: 'cache', label: 'Cache', num: true, hideNarrow: true, sort: (a, b) => a.totals.cache_hit_rate - b.totals.cache_hit_rate },
    { key: 'cost', label: 'Est. cost', num: true, sort: (a, b) => a.totals.cost_usd - b.totals.cost_usd },
    { key: 'activity', label: 'Active', num: true, hideNarrow: true, sort: (a, b) => a.last_activity_at - b.last_activity_at },
  ];
</script>

<section class="eliv-usg-panel" aria-label="Top sessions">
  <header class="eliv-usg-panel-head">
    <h2 class="eliv-usg-panel-title">Top sessions</h2>
    <span class="eliv-usg-count">{sessions.length}</span>
  </header>

  <div class="eliv-usg-table">
    <DataTable
      caption="Top sessions by token usage and estimated API cost"
      rows={sessions}
      {columns}
      rowKey={(row) => row.session_key}
      bind:sort
    >
      {#snippet cell(row, column)}
        {#if column.key === 'title'}
          {#if row.eliv_session_id !== undefined && row.eliv_session_id !== null && isSessionOpenable(row.eliv_session_id)}
            {@const sid = row.eliv_session_id}
            <button
              type="button"
              class="eliv-usg-sess-btn"
              title={`${row.title} (${row.profile_name})`}
              onclick={() => onOpenSession(sid)}
            >
              <HarnessMark harness={row.harness} size="sm" badge={profileBadges.get(row.profile_name)} />
              <span class="eliv-usg-ellipsis">{row.title}</span>
            </button>
          {:else}
            <span class="eliv-usg-sess-static" title={row.title}>
              <HarnessMark harness={row.harness} size="sm" badge={profileBadges.get(row.profile_name)} />
              <span class="eliv-usg-ellipsis">{row.title}</span>
            </span>
          {/if}
        {:else if column.key === 'model'}
          <span class="eliv-usg-mono eliv-usg-muted">{row.primary_model || '—'}</span>
        {:else if column.key === 'tokens'}
          <span class="eliv-usg-mono">{formatCompactTokens(row.totals.total_tokens)}</span>
        {:else if column.key === 'cache'}
          <span class="eliv-usg-mono eliv-usg-ok">{formatCachePercent(row.totals.cache_hit_rate)}</span>
        {:else if column.key === 'cost'}
          <span class="eliv-usg-mono">
            {row.totals.cost_usd > 0 ? formatUsd(row.totals.cost_usd) : row.totals.unpriced_tokens > 0 ? 'Unpriced' : '$0.00'}
          </span>
        {:else}
          <span class="eliv-usg-muted"><Time value={row.last_activity_at} mode="relative" tip={false} /></span>
        {/if}
      {/snippet}
    </DataTable>
  </div>
</section>
