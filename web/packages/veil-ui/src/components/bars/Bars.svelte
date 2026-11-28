<script module lang="ts">
  export interface Bar {
    /** What is compared: "eliv-core". */
    readonly label: string;
    readonly value: number;
  }
</script>

<script lang="ts">
  import { figure, withUnit, type Unit } from '../../core/figure/figure';
  import { shares } from './share';
  import './bars.css';

  let {
    items,
    label,
    unit,
    marked,
    max,
    mono = false,
    format = figure,
  }: {
    /** A few values, in the order they are best read: usually largest first. */
    items: readonly Bar[];
    /** What the bars compare: "Test duration by crate". */
    label: string;
    /** Said after each value: "ms". */
    unit?: Unit;
    /** The label of the one bar the comparison is about (the current build, the baseline), drawn in the accent. */
    marked?: string;
    /** A fixed end for the scale, when bars in several groups must compare; otherwise the largest value. */
    max?: number;
    /** The labels are identifiers. */
    mono?: boolean;
    format?: (value: number) => string;
  } = $props();

  const lengths = $derived(shares(items.map((item) => item.value), max));
</script>

<ul class="vl-bars" aria-label={label} data-mono={mono ? '' : undefined}>
  {#each items as item, index (item.label)}
    <li class="vl-bars-row" data-marked={item.label === marked ? '' : undefined}>
      <span class="vl-bars-label">{item.label}</span>
      <span class="vl-bars-track" aria-hidden="true">
        <span class="vl-bars-bar" style:--vl-bars-share={`${(lengths[index] ?? 0) * 100}%`}></span>
      </span>
      <span class="vl-bars-value">{withUnit(item.value, format(item.value), unit)}</span>
    </li>
  {/each}
</ul>
