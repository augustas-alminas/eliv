<script lang="ts">
  import './placeholder.css';

  let {
    lines,
    label = 'Placeholder text',
  }: {
    /** Each line's width in percent, the last one short like a real paragraph's. */
    lines: readonly number[];
    label?: string;
  } = $props();
</script>

<!-- Placeholder bars that hold text rhythm while real content loads. -->
<div class="vl-placeholder" role="img" aria-label={label}>
  {#each lines as width, index (index)}<span class="vl-placeholder-line" style:width={`${width}%`}></span>{/each}
</div>
