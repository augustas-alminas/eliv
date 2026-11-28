<script lang="ts">
  import { figure, withUnit, type Unit } from '../../core/figure/figure';
  import { spark, sparkSummary } from './spark';
  import './sparkline.css';

  let {
    values,
    label,
    unit,
    format = figure,
  }: {
    /** Oldest first; the last is the latest, and the one marked. */
    values: readonly number[];
    /** What the series is: "Build duration, last 20 runs". */
    label: string;
    /** Said after each figure in the summary: "s". */
    unit?: Unit;
    format?: (value: number) => string;
  } = $props();

  const drawn = $derived(spark(values));
  const summary = $derived(sparkSummary(values, (value) => withUnit(value, format(value), unit)));
</script>

<span class="vl-spark" role="img" aria-label={`${label}: ${summary}`}>
  {#if drawn.points !== ''}
    <svg class="vl-spark-line" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true" focusable="false">
      <polyline points={drawn.points} vector-effect="non-scaling-stroke" />
    </svg>
  {/if}
  {#if drawn.end !== undefined}
    <span class="vl-spark-end" style:--vl-spark-x={`${drawn.end.x}%`} style:--vl-spark-y={`${drawn.end.y}%`}></span>
  {/if}
</span>
