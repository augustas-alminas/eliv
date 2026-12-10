<script lang="ts">
  import { untrack } from 'svelte';
  import { Icon, Menu, Notice, Segmented, Spinner, Time, useToaster, type MenuEntry } from 'veil-ui';
  import {
    formatCachePercent,
    formatCompactTokens,
    formatUsd,
    useWorkbench,
    type UsageRange,
  } from '$core';
  import { CHART_MODE_SEGMENTS, RANGE_SEGMENTS, UsageControl, type UsageChartMode } from './usage-control.svelte';
  import UsageAccessDialog from './UsageAccessDialog.svelte';
  import UsageCharts from './UsageCharts.svelte';
  import UsageModelsTable from './UsageModelsTable.svelte';
  import UsagePricingDialog from './UsagePricingDialog.svelte';
  import UsageProfilesPanel from './UsageProfilesPanel.svelte';
  import UsageShareDialog from './UsageShareDialog.svelte';
  import UsageTopSessions from './UsageTopSessions.svelte';
  import './usage.css';

  const store = useWorkbench();
  const toaster = useToaster();
  const ctrl = new UsageControl();

  const eligibleProfiles = $derived(
    store.profiles.filter((p) => p.harness !== 'shell' && p.supports_usage !== false),
  );
  const selectedProfileLabel = $derived(
    ctrl.profileFilter === ''
      ? undefined
      : (eligibleProfiles.find((p) => p.name === ctrl.profileFilter)?.label ?? ctrl.profileFilter),
  );
  const hasData = $derived((ctrl.summary?.totals.turns ?? 0) > 0);
  const hasExternalAccess = $derived(
    eligibleProfiles.some((p) => ctrl.config?.external_log_access[p.name] === true),
  );
  const configReady = $derived(ctrl.config !== null);

  const menuEntries = $derived<readonly MenuEntry[]>([
    {
      label: 'Include external local logs',
      checked: hasExternalAccess && ctrl.source === 'all',
      ...(configReady ? {} : { disabled: true as const }),
      act: () => {
        if (!hasExternalAccess) {
          ctrl.accessDialogOpen = true;
          return;
        }
        ctrl.toggleSource();
      },
    },
    'separator',
    {
      label: 'Share snapshot…',
      icon: 'copy',
      ...(hasData ? {} : { disabled: true as const }),
      act: () => {
        ctrl.shareDialogOpen = true;
      },
    },
    {
      label: 'Log sources & retention…',
      icon: 'sliders',
      ...(configReady ? {} : { disabled: true as const }),
      act: () => {
        ctrl.accessDialogOpen = true;
      },
    },
    {
      label: 'Rescan local logs',
      icon: 'refresh',
      act: () => {
        void ctrl.refresh(store, toaster);
      },
    },
  ]);

  $effect(() => {
    void ctrl.range;
    void ctrl.source;
    void ctrl.profileFilter;
    void store.usageRevision;
    untrack(() => {
      void ctrl.loadAll(store);
    });
  });

  $effect(() => {
    if (ctrl.summary?.indexer.indexing !== true) return;
    const timer = setInterval(() => {
      void ctrl.loadAll(store, true);
    }, 3000);
    return () => {
      clearInterval(timer);
    };
  });
</script>

<div class="eliv-usg">
  <div class="eliv-usg-scroll">
    <div class="eliv-usg-wrap">
      <header class="eliv-usg-head">
        <div class="eliv-usg-title-row">
          <h1 class="eliv-usg-title">Usage</h1>
          {#if selectedProfileLabel !== undefined}
            <button type="button" class="eliv-usg-chip" onclick={() => (ctrl.profileFilter = '')}>
              <span>{selectedProfileLabel}</span>
              <Icon name="x" />
            </button>
          {/if}
          {#if hasExternalAccess && ctrl.source === 'eliv'}
            <button type="button" class="eliv-usg-chip" onclick={() => (ctrl.source = 'all')}>
              <span>ELIV only</span>
              <Icon name="x" />
            </button>
          {/if}
          {#if ctrl.summary?.indexer.indexing === true}
            <span class="eliv-usg-indexing">
              <Spinner size="sm" tone="info" />
              <span>Scanning ({ctrl.summary.indexer.pending_files})…</span>
            </span>
          {:else if ctrl.fetching && ctrl.summary !== null}
            <span class="eliv-usg-indexing">
              <Spinner size="sm" tone="info" />
            </span>
          {:else if ctrl.summary?.indexer.last_scanned_at !== undefined && ctrl.summary.indexer.last_scanned_at !== null}
            <span class="eliv-usg-indexing">
              Updated <Time value={ctrl.summary.indexer.last_scanned_at} mode="relative" tip={false} />
            </span>
          {/if}
        </div>

        <div class="eliv-usg-controls">
          <Segmented
            label="Chart metric"
            value={ctrl.mode}
            segments={CHART_MODE_SEGMENTS}
            onchange={(v) => {
              ctrl.mode = v as UsageChartMode;
            }}
          />
          <Segmented
            label="Timeframe"
            value={ctrl.range}
            segments={RANGE_SEGMENTS}
            onchange={(v) => {
              ctrl.range = v as UsageRange;
            }}
          />
          <Menu label="Usage options" entries={menuEntries} />
        </div>
      </header>

      {#if ctrl.error !== null}
        <Notice tone="fail" title="Could not load usage">{ctrl.error}</Notice>
      {/if}

      {#if ctrl.summary !== null}
        {@const t = ctrl.summary.totals}
        {@const promptTokens = t.uncached_input_tokens + t.cache_read_tokens + t.cache_write_tokens}
        {@const avgDayCost = t.active_days > 0 ? t.cost_usd / t.active_days : 0}
        <section class="eliv-usg-hero" aria-label="Usage summary">
          <div class="eliv-usg-metric">
            <span class="eliv-usg-metric-label">Estimated cost</span>
            <span class="eliv-usg-metric-val">{formatUsd(t.cost_usd)}</span>
            <span class="eliv-usg-metric-sub">
              {#if t.unpriced_tokens > 0 && avgDayCost > 0}
                Avg {formatUsd(avgDayCost)}/day · {formatCompactTokens(t.unpriced_tokens)} unpriced
              {:else if t.unpriced_tokens > 0}
                {formatCompactTokens(t.unpriced_tokens)} unpriced
              {:else if avgDayCost > 0}
                Avg {formatUsd(avgDayCost)}/active day
              {:else}
                API-equivalent value
              {/if}
            </span>
          </div>

          <div class="eliv-usg-metric">
            <span class="eliv-usg-metric-label">Total tokens</span>
            <span class="eliv-usg-metric-val">{formatCompactTokens(t.total_tokens)}</span>
            <span class="eliv-usg-metric-sub">
              {formatCompactTokens(promptTokens)} in · {formatCompactTokens(t.output_tokens)} out
            </span>
          </div>

          <div class="eliv-usg-metric">
            <span class="eliv-usg-metric-label">Cache savings</span>
            <span class="eliv-usg-metric-val eliv-usg-ok">
              {t.cache_savings_usd > 0 ? formatUsd(t.cache_savings_usd) : formatCachePercent(t.cache_hit_rate)}
            </span>
            <span class="eliv-usg-metric-sub">
              {formatCachePercent(t.cache_hit_rate)} hit · {formatCompactTokens(t.cache_read_tokens)} cached
            </span>
          </div>

          <div class="eliv-usg-metric">
            <span class="eliv-usg-metric-label">Activity</span>
            <span class="eliv-usg-metric-val">{t.sessions}</span>
            <span class="eliv-usg-metric-sub">
              {formatCompactTokens(t.turns)} turns · {t.active_days} active {t.active_days === 1 ? 'day' : 'days'}
            </span>
          </div>
        </section>

        <UsageCharts summary={ctrl.summary} mode={ctrl.mode} />

        <div class="eliv-usg-grid">
          <UsageProfilesPanel
            profiles={ctrl.summary.profiles}
            mode={ctrl.mode}
            activeProfile={ctrl.profileFilter}
            {hasExternalAccess}
            onOpenAccess={configReady
              ? () => {
                  ctrl.accessDialogOpen = true;
                }
              : undefined}
            onSelectProfile={(name) => ctrl.toggleProfileFilter(name)}
          />
          <UsageModelsTable
            models={ctrl.summary.models}
            onEditPricing={(model) => {
              ctrl.pricingTarget = model;
            }}
          />
        </div>

        {#if ctrl.summary.top_sessions.length > 0}
          <UsageTopSessions
            sessions={ctrl.summary.top_sessions}
            profileBadges={store.profileBadges}
            isSessionOpenable={(sid) => store.sessionById.has(sid)}
            onOpenSession={(sid) => store.selectSession(sid)}
          />
        {/if}
      {:else if ctrl.loading}
        <div class="eliv-usg-loading">
          <Spinner size="md" />
          <span>Loading usage…</span>
        </div>
      {/if}
    </div>
  </div>

  <UsageAccessDialog
    bind:open={ctrl.accessDialogOpen}
    profiles={store.profiles}
    profileBadges={store.profileBadges}
    config={ctrl.config}
    saving={ctrl.saving}
    onSave={(access, retention) => void ctrl.saveAccess(store, access, retention, toaster)}
  />

  <UsagePricingDialog
    bind:target={ctrl.pricingTarget}
    catalog={ctrl.catalog}
    saving={ctrl.saving}
    onSave={(model, opts) => void ctrl.saveModelPricing(store, model, opts, toaster)}
  />

  {#if ctrl.summary !== null}
    <UsageShareDialog
      bind:open={ctrl.shareDialogOpen}
      summary={ctrl.summary}
      profileLabel={selectedProfileLabel}
    />
  {/if}
</div>
