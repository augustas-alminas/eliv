<script lang="ts">
  import { DataTable, type Column, type SortState } from 'veil-ui';
  import { formatCachePercent, formatCompactTokens, formatUsd, type ModelUsageSummary } from '$core';

  let {
    models,
    onEditPricing,
  }: {
    models: readonly ModelUsageSummary[];
    onEditPricing: (model: ModelUsageSummary) => void;
  } = $props();

  let sort = $state<SortState | null>({ key: 'cost', direction: 'descending' });

  const columns: readonly Column<ModelUsageSummary>[] = [
    { key: 'model', label: 'Model', sort: (a, b) => a.model.localeCompare(b.model) },
    { key: 'tokens', label: 'Tokens', num: true, sort: (a, b) => a.totals.total_tokens - b.totals.total_tokens },
    { key: 'cache', label: 'Cache', num: true, sort: (a, b) => a.totals.cache_hit_rate - b.totals.cache_hit_rate },
    { key: 'cost', label: 'Est. cost', num: true, sort: (a, b) => a.totals.cost_usd - b.totals.cost_usd },
  ];
</script>

<section class="eliv-usg-panel" aria-label="Models">
  <header class="eliv-usg-panel-head">
    <h2 class="eliv-usg-panel-title">Models</h2>
    <span class="eliv-usg-muted">Click a cost to edit rates</span>
  </header>

  {#if models.length === 0}
    <p class="eliv-usg-empty-note">No model usage in this range.</p>
  {:else}
    <div class="eliv-usg-table">
      <DataTable caption="Model token usage and estimated API cost" rows={models} {columns} rowKey={(row) => row.model} bind:sort>
        {#snippet cell(row, column)}
          {#if column.key === 'model'}
            <span class="eliv-usg-model-name" title={row.model}>{row.model}</span>
          {:else if column.key === 'tokens'}
            <span
              class="eliv-usg-mono"
              title={`${formatCompactTokens(row.totals.uncached_input_tokens)} in · ${formatCompactTokens(row.totals.cache_read_tokens)} cache read · ${formatCompactTokens(row.totals.cache_write_tokens)} write · ${formatCompactTokens(row.totals.output_tokens)} out`}
            >
              {formatCompactTokens(row.totals.total_tokens)}
            </span>
          {:else if column.key === 'cache'}
            <span class="eliv-usg-mono eliv-usg-ok">{formatCachePercent(row.totals.cache_hit_rate)}</span>
          {:else if row.cost_source === 'unpriced'}
            <button type="button" class="eliv-usg-price-btn" data-unpriced="" onclick={() => onEditPricing(row)}>
              Set price
            </button>
          {:else}
            <button
              type="button"
              class="eliv-usg-price-btn"
              title={row.alias_target !== undefined && row.alias_target !== null
                ? `Mapped to ${row.alias_target} · Click to edit`
                : 'Click to edit pricing'}
              onclick={() => onEditPricing(row)}
            >
              {formatUsd(row.totals.cost_usd)}
            </button>
          {/if}
        {/snippet}
      </DataTable>
    </div>
  {/if}
</section>
