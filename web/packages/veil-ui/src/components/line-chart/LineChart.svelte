<script lang="ts">
  import { figure, unitName, withUnit, type Unit } from '../../core/figure/figure';
  import { chartKey, xOf, yOf, type ChartSeries } from './chart';
  import { ChartControl } from './chart.svelte';
  import './line-chart.css';

  let {
    caption,
    x,
    series,
    unit,
    zero = true,
    marked,
    format = figure,
  }: {
    /** What the chart shows, for a screen reader: "Request latency in ms over the last 20 builds". */
    caption: string;
    /** The points' names, oldest first: build ids or dates. */
    x: readonly string[];
    /** One to three series; each is told apart by its dash and its name at the line's end, never by colour alone. */
    series: readonly ChartSeries[];
    unit?: Unit;
    /** The scale starts at zero, a quantity's honest floor; off, it starts at the round tick under the lowest figure,
     * and the key says where. */
    zero?: boolean;
    /** One point the reading is about, ruled and named: "this build". */
    marked?: { readonly at: string; readonly note: string };
    format?: (value: number) => string;
  } = $props();

  const said = (value: number): string => withUnit(value, format(value), unit);
  const chart = new ChartControl({ x: () => x, series: () => series, zero: () => zero, said });
  const markedAt = $derived(marked === undefined ? -1 : x.indexOf(marked.at));
  const key = $derived(
    chartKey({ unit: unitName(unit), floor: zero ? undefined : format(chart.scale.min), note: markedAt >= 0 ? marked?.note : undefined }),
  );
</script>

<figure class="vl-chart">
  <div class="vl-chart-body">
    <div class="vl-chart-y" aria-hidden="true">
      {#each chart.scale.ticks as tick (tick)}
        <span style:--vl-chart-y={`${yOf(tick, chart.scale)}%`}>{format(tick)}</span>
      {/each}
    </div>
    <div
      class="vl-chart-plot"
      role="slider"
      tabindex="0"
      aria-label={caption}
      aria-valuemin={0}
      aria-valuemax={Math.max(0, x.length - 1)}
      aria-valuenow={chart.at}
      aria-valuetext={chart.text}
      bind:clientHeight={chart.height}
      bind:clientWidth={chart.width}
      onkeydown={(event) => chart.onKey(event)}
      onpointermove={(event) => chart.onPointer(event)}
      onpointerleave={() => chart.rest()}
      onblur={() => chart.rest()}
    >
      <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true" focusable="false">
        {#each chart.scale.ticks as tick (tick)}
          {@const y = yOf(tick, chart.scale)}
          <line class="vl-chart-grid" x1="0" x2="100" y1={y} y2={y} vector-effect="non-scaling-stroke" />
        {/each}
        {#if markedAt >= 0}
          {@const mx = xOf(markedAt, x.length)}
          <line class="vl-chart-rule" x1={mx} x2={mx} y1="0" y2="100" vector-effect="non-scaling-stroke" />
        {/if}
        {#if chart.cursor !== undefined}
          {@const cx = xOf(chart.cursor, x.length)}
          <line class="vl-chart-cursor" x1={cx} x2={cx} y1="0" y2="100" vector-effect="non-scaling-stroke" />
        {/if}
        {#each chart.drawn as line, index (series[index]?.key)}
          {#each line.runs as points, run (run)}
            <polyline data-series={index + 1} {points} vector-effect="non-scaling-stroke" />
          {/each}
        {/each}
      </svg>
      {#each chart.drawn as line, index (series[index]?.key)}
        {#each [...line.lone, ...(line.end === undefined ? [] : [line.end])] as point, place (place)}
          <span class="vl-chart-point" data-series={index + 1} style:--vl-chart-x={`${point.x}%`} style:--vl-chart-y={`${point.y}%`}
          ></span>
        {/each}
      {/each}
      {#if marked !== undefined && markedAt >= 0}
        <span class="vl-chart-note" style:--vl-chart-x={`${xOf(markedAt, x.length)}%`}>{marked.note}</span>
      {/if}
      {#if chart.cursor !== undefined}
        {@const rx = xOf(chart.cursor, x.length)}
        <div class="vl-chart-readout" style:--vl-chart-x={`${rx}%`} data-flip={rx > 50 ? '' : undefined} aria-hidden="true">
          <span class="vl-chart-readout-x">{x[chart.cursor]}</span>
          {#each series as line, index (line.key)}
            {@const value = line.values[chart.cursor]}
            <span class="vl-chart-readout-row" data-series={index + 1}
              ><span class="vl-chart-swatch"></span>{line.label}<span class="vl-chart-readout-value"
                >{value === undefined ? '—' : said(value)}</span
              ></span
            >
          {/each}
        </div>
      {/if}
    </div>
    <div class="vl-chart-names" aria-hidden="true">
      {#each series as line, index (line.key)}
        {@const end = chart.drawn[index]?.end}
        <span data-series={index + 1} style:top={`${chart.names[index] ?? 0}px`}
          ><span class="vl-chart-swatch"></span>{line.label}{#if end !== undefined}
            <span class="vl-chart-name-value">{format(end.value)}</span>{/if}</span
        >
      {/each}
    </div>
    <div class="vl-chart-x" aria-hidden="true">
      {#each chart.ticks as index (index)}
        <span style:--vl-chart-x={`${xOf(index, x.length)}%`}>{x[index]}</span>
      {/each}
    </div>
  </div>
  {#if key !== ''}<figcaption class="vl-chart-key">{key}</figcaption>{/if}
  <!-- A table in a box of its own: a table never shrinks to the box it is given, so the box clips it. -->
  <div class="vl-chart-said">
  <table>
    <caption>{caption}</caption>
    <thead>
      <tr><th scope="col">Point</th>{#each series as line (line.key)}<th scope="col">{line.label}</th>{/each}</tr>
    </thead>
    <tbody>
      {#each x as name, index (index)}
        <tr>
          <th scope="row">{name}</th>
          {#each series as line (line.key)}
            {@const value = line.values[index]}
            <td>{value === undefined ? 'no value' : said(value)}</td>
          {/each}
        </tr>
      {/each}
    </tbody>
  </table>
  </div>
</figure>
