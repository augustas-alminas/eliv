<script lang="ts">
  import { read } from './reading';
  import './delta.css';

  let {
    value,
    unit,
    better,
    digits = 1,
    words = false,
  }: {
    /** The change itself, signed: 4.2 for a rise of 4.2, -1.3 for a fall. */
    value: number;
    /** "%", "ms", "GB": written after the figure with a space. */
    unit?: string;
    /** Which way is good for this metric: up for throughput, down for duration, none for a count. */
    better: 'up' | 'down' | 'none';
    digits?: number;
    /** Write the verdict beside the figure; otherwise only a screen reader hears it. */
    words?: boolean;
  } = $props();

  const reading = $derived(read(value, better, digits));
</script>

<span class="vl-delta" data-direction={reading.direction} data-verdict={reading.verdict}>
  <span class="vl-delta-mark" aria-hidden="true"></span>
  <span class="vl-delta-figure">{reading.text}{#if unit !== undefined}&nbsp;{unit}{/if}</span>
  {#if reading.verdict !== undefined}
    <span class="vl-delta-verdict" data-shown={words ? '' : undefined}>{words ? reading.verdict : `, ${reading.verdict}`}</span>
  {/if}
</span>
