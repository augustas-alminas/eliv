<script lang="ts">
  import { Button, Dialog, Meter, Tag, copyText, useToaster } from 'veil-ui';
  import {
    buildUsageShareSvg,
    buildUsageShareText,
    formatCachePercent,
    formatCompactTokens,
    formatUsd,
    HarnessMark,
    USAGE_RANGE_LABELS,
    type UsageSummaryResponse,
  } from '$core';

  let {
    open = $bindable(false),
    summary,
    profileLabel,
  }: {
    open: boolean;
    summary: UsageSummaryResponse;
    profileLabel?: string | undefined;
  } = $props();

  const toaster = useToaster();
  const topProfiles = $derived(summary.profiles.slice(0, 4));
  const maxTokens = $derived(Math.max(1, ...topProfiles.map((p) => p.totals.total_tokens)));

  async function copySummary(): Promise<void> {
    try {
      await copyText(buildUsageShareText(summary, profileLabel));
      toaster.show('Usage summary copied');
    } catch {
      toaster.show('Could not copy to clipboard');
    }
  }

  function downloadSvg(): void {
    const svg = buildUsageShareSvg(summary, profileLabel);
    const blob = new Blob([svg], { type: 'image/svg+xml;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement('a');
    anchor.href = url;
    anchor.download = `eliv-usage-${summary.range}.svg`;
    anchor.click();
    URL.revokeObjectURL(url);
    toaster.show('Downloaded usage card SVG');
  }
</script>

<Dialog bind:open title="Share usage snapshot">
  <div class="eliv-usg-share-card">
    <div class="eliv-usg-share-top">
      <span class="eliv-usg-share-kicker">ELIV · LOCAL USAGE SNAPSHOT</span>
      <Tag face="mono">{USAGE_RANGE_LABELS[summary.range]}</Tag>
    </div>

    <div class="eliv-usg-share-hero">
      <div>
        <div class="eliv-usg-muted">Est. API-equivalent value</div>
        <div class="eliv-usg-share-cost">{formatUsd(summary.totals.cost_usd)}</div>
      </div>
      {#if summary.totals.cache_savings_usd > 0}
        <div class="eliv-usg-share-saved">
          <div class="eliv-usg-muted">Cache savings</div>
          <div class="eliv-usg-share-saved-val">+{formatUsd(summary.totals.cache_savings_usd)}</div>
        </div>
      {/if}
    </div>

    <div class="eliv-usg-share-stats">
      <div>
        <div class="eliv-usg-muted">Total tokens</div>
        <div class="eliv-usg-share-stat-v">{formatCompactTokens(summary.totals.total_tokens)}</div>
      </div>
      <div>
        <div class="eliv-usg-muted">Cache hit rate</div>
        <div class="eliv-usg-share-stat-v eliv-usg-ok">{formatCachePercent(summary.totals.cache_hit_rate)}</div>
      </div>
      <div>
        <div class="eliv-usg-muted">Sessions · Turns</div>
        <div class="eliv-usg-share-stat-v">{summary.totals.sessions} · {summary.totals.turns}</div>
      </div>
    </div>

    {#if topProfiles.length > 0 && profileLabel === undefined}
      <div class="eliv-usg-share-profiles">
        {#each topProfiles as prof (prof.profile_name)}
          <div class="eliv-usg-share-prof-row">
            <span class="eliv-usg-profile-id">
              <HarnessMark harness={prof.harness} size="sm" badge={prof.badge} />
              <span>{prof.label}</span>
            </span>
            <Meter
              label={prof.label}
              figure={`${formatUsd(prof.totals.cost_usd)} · ${formatCompactTokens(prof.totals.total_tokens)}`}
              value={Math.min(1, prof.totals.total_tokens / maxTokens)}
            />
          </div>
        {/each}
      </div>
    {/if}
  </div>

  {#snippet foot()}
    <Button variant="secondary" onclick={() => (open = false)}>Close</Button>
    <Button variant="secondary" icon="download" onclick={downloadSvg}>Download SVG</Button>
    <Button variant="primary" icon="copy" onclick={() => void copySummary()}>Copy summary</Button>
  {/snippet}
</Dialog>
