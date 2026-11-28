<script lang="ts">
  import { figure, unitName, withUnit, type Unit } from '../../core/figure/figure';
  import { yOf } from '../../core/scale/scale';
  import { middleOf } from './columns';
  import { ColumnsControl } from './columns-control.svelte';
  import './columns.css';

  let {
    caption,
    x,
    values,
    unit,
    marked,
    whole = false,
    format = figure,
  }: {
    /** What the chart shows, for a screen reader: "Sessions per day, last 30 days". */
    caption: string;
    /** The columns' names, oldest first: days or builds. */
    x: readonly string[];
    /** One figure per column; undefined where there is none, which draws no column. */
    values: readonly (number | undefined)[];
    /** Said after each figure: "sessions". */
    unit?: Unit | undefined;
    /** The one column the reading is about, drawn in the accent and named on the axis with its note: "today". */
    marked?: { readonly at: string; readonly note: string } | undefined;
    /** The figures count whole things, so the scale's ticks are whole numbers. */
    whole?: boolean;
    format?: (value: number) => string;
  } = $props();

  const said = (value: number): string => withUnit(value, format(value), unit);
  const chart = new ColumnsControl({ x: () => x, values: () => values, whole: () => whole, said });
  const markedAt = $derived(marked === undefined ? -1 : x.indexOf(marked.at));
  // The marked column is always named on the axis, with its note: "12 May, today".
  const ticks = $derived(markedAt < 0 || chart.ticks.includes(markedAt) ? chart.ticks : [...chart.ticks, markedAt].toSorted((a, b) => a - b));
</script>

<figure class="vl-columns">
  <div class="vl-columns-body">
    <div class="vl-columns-y" aria-hidden="true">
      {#each chart.scale.ticks as tick (tick)}<span style:--vl-columns-y={`${yOf(tick, chart.scale)}%`}>{format(tick)}</span>{/each}
    </div>
    <div
      class="vl-columns-plot"
      role="slider"
      tabindex="0"
      aria-label={caption}
      aria-valuemin={0}
      aria-valuemax={Math.max(0, x.length - 1)}
      aria-valuenow={chart.at}
      aria-valuetext={chart.text}
      bind:clientWidth={chart.width}
      onkeydown={(event) => chart.onKey(event)}
      onpointermove={(event) => chart.onPointer(event)}
      onpointerleave={() => chart.rest()}
      onblur={() => chart.rest()}
    >
      {#each chart.scale.ticks as tick (tick)}<span class="vl-columns-grid" style:--vl-columns-y={`${yOf(tick, chart.scale)}%`}></span>{/each}
      <div class="vl-columns-bars" aria-hidden="true">
        {#each values as value, index (index)}
          <span class="vl-columns-slot" data-marked={index === markedAt ? '' : undefined} data-at={index === chart.cursor ? '' : undefined}>
            {#if value !== undefined}<span class="vl-columns-bar" style:--vl-columns-h={`${100 - yOf(value, chart.scale)}%`}></span>{/if}
          </span>
        {/each}
      </div>
      {#if chart.cursor !== undefined}
        {@const at = middleOf(chart.cursor, x.length)}
        {@const value = values[chart.cursor]}
        <div class="vl-columns-readout" style:--vl-columns-x={`${at}%`} data-flip={at > 50 ? '' : undefined} aria-hidden="true">
          <span class="vl-columns-readout-x">{x[chart.cursor]}</span>
          <span class="vl-columns-readout-value">{value === undefined ? 'No value' : said(value)}</span>
        </div>
      {/if}
    </div>
    <div class="vl-columns-x" aria-hidden="true">
      {#each ticks as index (index)}
        <span style:--vl-columns-x={`${middleOf(index, x.length)}%`} data-marked={index === markedAt ? '' : undefined}
          >{x[index]}{#if index === markedAt && marked !== undefined}, {marked.note}{/if}</span
        >
      {/each}
    </div>
  </div>
  {#if unit !== undefined}<figcaption class="vl-columns-key">{unitName(unit)}</figcaption>{/if}
  <!-- A table in a box of its own: a table never shrinks to the box it is given, so the box clips it. -->
  <div class="vl-columns-said">
  <table>
    <caption>{caption}</caption>
    <thead><tr><th scope="col">Column</th><th scope="col">Figure</th></tr></thead>
    <tbody>
      {#each x as name, index (index)}
        {@const value = values[index]}
        <tr><th scope="row">{name}</th><td>{value === undefined ? 'no value' : said(value)}</td></tr>
      {/each}
    </tbody>
  </table>
  </div>
</figure>
