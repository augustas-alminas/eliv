<script lang="ts">
  import './skeleton.css';

  let {
    lines = [100],
    label,
  }: {
    /** Each line's width in percent. */
    lines?: readonly number[];
    /** "Loading runs" */
    label: string;
  } = $props();
</script>

<div class="vl-skeleton" role="status" aria-label={label} aria-busy="true">
  {#each lines as width, index (index)}<span class="vl-skeleton-line" style:width={`${width}%`}></span>{/each}
</div>
