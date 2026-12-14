<script lang="ts">
  import {
    formatCachePercent,
    formatCompactTokens,
    formatUsd,
    HarnessMark,
    type ProfileUsageSummary,
  } from '$core';
  import type { UsageChartMode } from './usage-control.svelte';

  let {
    profiles,
    mode,
    activeProfile,
    hasExternalAccess = false,
    onOpenAccess,
    onSelectProfile,
  }: {
    profiles: readonly ProfileUsageSummary[];
    mode: UsageChartMode;
    activeProfile: string;
    hasExternalAccess?: boolean;
    onOpenAccess?: (() => void) | undefined;
    onSelectProfile: (name: string) => void;
  } = $props();

  const maxCost = $derived(Math.max(0.0001, ...profiles.map((p) => p.totals.cost_usd)));
  const maxTokens = $derived(Math.max(1, ...profiles.map((p) => p.totals.total_tokens)));

  function sharePercent(p: ProfileUsageSummary): number {
    const ratio =
      mode === 'cost' && maxCost > 0.0001 ? p.totals.cost_usd / maxCost : p.totals.total_tokens / maxTokens;
    return Math.min(100, Math.max(ratio > 0 ? 3 : 0, ratio * 100));
  }
</script>

<section class="eliv-usg-panel" aria-label="Usage by profile">
  <header class="eliv-usg-panel-head">
    <h2 class="eliv-usg-panel-title">Profiles</h2>
    {#if activeProfile !== ''}
      <button type="button" class="eliv-usg-link-btn" onclick={() => onSelectProfile(activeProfile)}>
        Show all
      </button>
    {/if}
  </header>

  {#if profiles.length === 0}
    <p class="eliv-usg-empty-note">
      {hasExternalAccess ? 'No profile activity in this range.' : 'No ELIV session activity in this range.'}
      {#if !hasExternalAccess && onOpenAccess !== undefined}
        <button type="button" class="eliv-usg-link-btn" onclick={onOpenAccess}>Include external CLI logs…</button>
      {/if}
    </p>
  {:else}
    <ul class="eliv-usg-profile-list">
      {#each profiles as prof (prof.profile_name)}
        {@const selected = activeProfile === prof.profile_name}
        {@const primary =
          mode === 'tokens'
            ? formatCompactTokens(prof.totals.total_tokens)
            : prof.totals.cost_usd > 0 || prof.totals.unpriced_tokens === 0
              ? formatUsd(prof.totals.cost_usd)
              : 'Unpriced'}
        {@const secondary =
          mode === 'tokens'
            ? prof.totals.cost_usd > 0 || prof.totals.unpriced_tokens === 0
              ? formatUsd(prof.totals.cost_usd)
              : 'Unpriced'
            : `${formatCompactTokens(prof.totals.total_tokens)} tokens`}
        <li>
          <button
            type="button"
            class="eliv-usg-profile-row"
            data-selected={selected ? '' : undefined}
            aria-pressed={selected}
            onclick={() => onSelectProfile(prof.profile_name)}
          >
            <div class="eliv-usg-profile-top">
              <span class="eliv-usg-profile-id">
                <HarnessMark harness={prof.harness} size="sm" badge={prof.badge} />
                <span class="eliv-usg-profile-name">{prof.label}</span>
              </span>
              <span class="eliv-usg-profile-val">{primary}</span>
            </div>
            <div class="eliv-usg-bar" aria-hidden="true">
              <span class="eliv-usg-bar-fill" style:width={`${sharePercent(prof)}%`}></span>
            </div>
            <div class="eliv-usg-profile-meta">
              <span>
                {secondary}
                {#if prof.totals.unpriced_tokens > 0 && prof.totals.cost_usd > 0}
                  · {formatCompactTokens(prof.totals.unpriced_tokens)} unpriced
                {/if}
              </span>
              <span class="eliv-usg-ok">{formatCachePercent(prof.totals.cache_hit_rate)} cache</span>
            </div>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</section>
