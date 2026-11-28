<script lang="ts">
  import type { Snippet } from 'svelte';
  import './sub-rows.css';

  let {
    label,
    cols,
    indent = false,
    children,
  }: {
    /** What the nested list is: "Files changed in this repository". */
    label: string;
    /** The sub-rows' columns ("6.5rem minmax(0, 1fr) auto"). */
    cols?: string;
    /** Align under an Identity's name rather than its icon. */
    indent?: boolean;
    children: Snippet;
  } = $props();
</script>

<ul class="vl-sub-rows" data-indent={indent ? '' : undefined} style:--vl-sub-cols={cols} aria-label={label}>
  {@render children()}
</ul>
