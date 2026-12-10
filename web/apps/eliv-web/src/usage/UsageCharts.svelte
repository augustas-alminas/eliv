<script lang="ts">
  import {
    computeChartGeometry,
    computeTokenMix,
    formatCachePercent,
    formatCompactTokens,
    formatUsd,
    formatUsdAxis,
    nearestPointIndex,
    stepChartIndex,
    type UsageChartMode,
    type UsageSummaryResponse,
  } from '$core';

  let {
    summary,
    mode,
  }: {
    summary: UsageSummaryResponse;
    mode: UsageChartMode;
  } = $props();

  const gradId = $props.id();
  let scaleMode = $state<'linear' | 'log'>('linear');
  let hoverIdx = $state<number | null>(null);
  let hostWidth = $state(920);

  const geom = $derived(computeChartGeometry(summary.series, mode, scaleMode === 'log', hostWidth));
  const hovered = $derived(hoverIdx === null ? null : (geom.points[hoverIdx] ?? null));
  const mix = $derived(computeTokenMix(summary.totals));
  const showRestingDots = $derived(geom.points.length <= 35);
  const periodWord = $derived(
    summary.granularity === 'hour' ? 'Hourly' : summary.granularity === 'week' ? 'Weekly' : 'Daily',
  );
  const heading = $derived(mode === 'cost' ? `${periodWord} estimated cost` : `${periodWord} token volume`);
  const formatY = $derived(mode === 'cost' ? formatUsdAxis : formatCompactTokens);
  const activeAriaText = $derived.by(() => {
    if (hovered === null) return `${heading}. Use left or right arrow keys to inspect buckets.`;
    const hp = hovered.point;
    return `${hp.label}: ${formatUsd(hp.cost_usd)}, ${formatCompactTokens(hp.total_tokens)} tokens, ${formatCachePercent(hp.cache_hit_rate)} cache hit`;
  });

  function handlePointerMove(event: PointerEvent): void {
    const el = event.currentTarget;
    if (!(el instanceof HTMLElement)) return;
    const rect = el.getBoundingClientRect();
    hoverIdx = nearestPointIndex(event.clientX - rect.left, rect.width, geom);
  }

  function handleKeyDown(event: KeyboardEvent): void {
    const next = stepChartIndex(hoverIdx, geom.points.length, event.key);
    if (next === undefined) return;
    event.preventDefault();
    hoverIdx = next;
  }
</script>

<section class="eliv-usg-panel" aria-label={heading}>
  <header class="eliv-usg-panel-head">
    <div class="eliv-usg-panel-title-wrap">
      <h2 class="eliv-usg-panel-title">{heading}</h2>
      {#if hovered !== null}
        {@const hp = hovered.point}
        <span class="eliv-usg-live-readout">
          <span class="eliv-usg-live-date">{hp.label}</span>
          <span class="eliv-usg-mono">{formatUsd(hp.cost_usd)}</span>
          <span class="eliv-usg-muted">·</span>
          <span class="eliv-usg-mono">{formatCompactTokens(hp.total_tokens)}</span>
          <span class="eliv-usg-muted">·</span>
          <span class="eliv-usg-mono eliv-usg-ok">{formatCachePercent(hp.cache_hit_rate)} cache</span>
        </span>
      {:else if mode === 'tokens'}
        <div class="eliv-usg-legend" aria-hidden="true">
          <span class="eliv-usg-legend-item"><span class="eliv-usg-dot" data-part="cache-write"></span>Total</span>
          <span class="eliv-usg-legend-item"><span class="eliv-usg-dot" data-part="cache-read"></span>Cached</span>
        </div>
      {/if}
    </div>

    <div class="eliv-usg-panel-right">
      {#if geom.avgValue !== null}
        <span class="eliv-usg-avg-badge">
          <span class="eliv-usg-avg-dash" aria-hidden="true"></span>
          <span>Avg {formatY(geom.avgValue)}</span>
        </span>
      {/if}
      <div class="eliv-usg-scale" role="group" aria-label="Chart scale">
        <button
          type="button"
          class="eliv-usg-scale-btn"
          data-active={scaleMode === 'linear' ? '' : undefined}
          onclick={() => {
            scaleMode = 'linear';
          }}>Linear</button
        >
        <button
          type="button"
          class="eliv-usg-scale-btn"
          data-active={scaleMode === 'log' ? '' : undefined}
          onclick={() => {
            scaleMode = 'log';
          }}>Log</button
        >
      </div>
    </div>
  </header>

  <div class="eliv-usg-svg-host">
    <div
      class="eliv-usg-svg-frame"
      role="slider"
      tabindex="0"
      aria-roledescription="interactive chart"
      aria-label={heading}
      aria-valuemin={0}
      aria-valuemax={Math.max(0, geom.points.length - 1)}
      aria-valuenow={hoverIdx ?? Math.max(0, geom.points.length - 1)}
      aria-valuetext={activeAriaText}
      bind:clientWidth={hostWidth}
      onpointerdown={handlePointerMove}
      onpointermove={handlePointerMove}
      onpointerleave={() => {
        hoverIdx = null;
      }}
      onfocus={() => {
        if (hoverIdx === null && geom.points.length > 0) hoverIdx = geom.points.length - 1;
      }}
      onblur={() => {
        hoverIdx = null;
      }}
      onkeydown={handleKeyDown}
    >
      <span class="eliv-usg-sr-only" aria-live="polite">{hovered === null ? '' : activeAriaText}</span>
      <svg
        class="eliv-usg-svg"
        viewBox={`0 0 ${String(geom.viewW)} ${String(geom.viewH)}`}
        role="img"
        aria-label={heading}
      >
      <defs>
        <linearGradient id={`${gradId}-area`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" class="eliv-usg-area-top" />
          <stop offset="100%" class="eliv-usg-area-bot" />
        </linearGradient>
        <linearGradient id={`${gradId}-cache`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" class="eliv-usg-cache-top" />
          <stop offset="100%" class="eliv-usg-cache-bot" />
        </linearGradient>
      </defs>

      {#each geom.ticks as tick (tick.value)}
        <line
          class="eliv-usg-grid-line"
          x1={geom.padLeft}
          x2={geom.viewW - geom.padRight}
          y1={tick.y}
          y2={tick.y}
        />
        <text class="eliv-usg-axis-txt" x={geom.padLeft - 10} y={tick.y + 3.5} text-anchor="end">
          {formatY(tick.value)}
        </text>
      {/each}

      {#if geom.avgY !== null}
        <line
          class="eliv-usg-avg-line"
          x1={geom.padLeft}
          x2={geom.viewW - geom.padRight}
          y1={geom.avgY}
          y2={geom.avgY}
        />
      {/if}

      {#if geom.areaPath !== ''}
        <path d={geom.areaPath} fill={`url(#${gradId}-area)`} />
        {#if mode === 'tokens' && geom.secondaryAreaPath !== ''}
          <path d={geom.secondaryAreaPath} fill={`url(#${gradId}-cache)`} />
        {/if}
        <path class="eliv-usg-line" d={geom.linePath} />
      {/if}

      {#if hovered !== null}
        <line
          class="eliv-usg-crosshair"
          x1={hovered.x}
          x2={hovered.x}
          y1={geom.padTop}
          y2={geom.baselineY}
        />
      {/if}

      {#each geom.points as pt (pt.point.key)}
        {@const isHover = hoverIdx === pt.index}
        {#if isHover || (showRestingDots && pt.active)}
          {#if isHover}
            <circle class="eliv-usg-pt-halo" cx={pt.x} cy={pt.y} r="7.5" />
          {/if}
          <circle
            class="eliv-usg-pt"
            data-active={isHover || pt.point.is_current ? '' : undefined}
            cx={pt.x}
            cy={pt.y}
            r={isHover ? 4.2 : 2.4}
          />
        {/if}
      {/each}

      {#each geom.xTickIndices as idx (idx)}
        {@const pt = geom.points[idx]}
        {#if pt !== undefined}
          <text
            class="eliv-usg-axis-txt"
            data-current={pt.point.is_current ? '' : undefined}
            x={pt.x}
            y={geom.viewH - 8}
            text-anchor={idx === 0 ? 'start' : idx === geom.points.length - 1 ? 'end' : 'middle'}
          >
            {pt.point.label}
          </text>
        {/if}
      {/each}
    </svg>

    {#if hovered !== null}
      {@const p = hovered.point}
      <div class="eliv-usg-tip" data-side={hovered.centerPct > 52 ? 'left' : 'right'}>
        <div class="eliv-usg-tip-head">
          <span class="eliv-usg-tip-date">{p.label}{p.is_current ? ' (current)' : ''}</span>
          <span class="eliv-usg-muted">{formatCompactTokens(p.turns)} {p.turns === 1 ? 'turn' : 'turns'}</span>
        </div>
        <div class="eliv-usg-tip-main">
          <span class="eliv-usg-mono eliv-usg-tip-cost">
            {mode === 'cost' ? formatUsd(p.cost_usd) : formatCompactTokens(p.total_tokens)}
          </span>
          <span class="eliv-usg-mono eliv-usg-ok">{formatCachePercent(p.cache_hit_rate)} cache</span>
        </div>
        <div class="eliv-usg-tip-rows">
          <div class="eliv-usg-tip-row">
            <span><span class="eliv-usg-dot" data-part="cache-read"></span>Cache read</span>
            <span class="eliv-usg-mono">{formatCompactTokens(p.cache_read_tokens)}</span>
          </div>
          <div class="eliv-usg-tip-row">
            <span><span class="eliv-usg-dot" data-part="cache-write"></span>Cache write</span>
            <span class="eliv-usg-mono">{formatCompactTokens(p.cache_write_tokens)}</span>
          </div>
          <div class="eliv-usg-tip-row">
            <span><span class="eliv-usg-dot" data-part="uncached"></span>Uncached</span>
            <span class="eliv-usg-mono">{formatCompactTokens(p.uncached_input_tokens)}</span>
          </div>
          <div class="eliv-usg-tip-row">
            <span><span class="eliv-usg-dot" data-part="output"></span>Output</span>
            <span class="eliv-usg-mono">{formatCompactTokens(p.output_tokens)}</span>
          </div>
          {#if p.unpriced_tokens > 0}
            <div class="eliv-usg-tip-row eliv-usg-tip-warn">
              <span>Unpriced</span>
              <span class="eliv-usg-mono">{formatCompactTokens(p.unpriced_tokens)}</span>
            </div>
          {/if}
        </div>
      </div>
    {/if}
    </div>
  </div>

  {#if summary.totals.total_tokens > 0}
    <footer class="eliv-usg-mix-foot">
      <div class="eliv-usg-mix-strip" aria-hidden="true">
        {#each mix as item (item.part)}
          {#if item.pct > 0}
            <span class="eliv-usg-mix-seg" data-part={item.part} style:width={`${item.pct}%`}></span>
          {/if}
        {/each}
      </div>
      <div class="eliv-usg-mix-inline">
        {#each mix as item (item.part)}
          <span class="eliv-usg-mix-item">
            <span class="eliv-usg-dot" data-part={item.part} aria-hidden="true"></span>
            <span>{item.label}</span>
            <span class="eliv-usg-mono eliv-usg-mix-val">{formatCompactTokens(item.tokens)}</span>
            <span class="eliv-usg-muted">
              ({item.pct >= 0.1 || item.tokens === 0 ? `${item.pct.toFixed(1)}%` : '<0.1%'})
            </span>
          </span>
        {/each}
      </div>
    </footer>
  {/if}
</section>
