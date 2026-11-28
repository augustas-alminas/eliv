<script lang="ts">
  import type { Snippet } from 'svelte';
  import './sub-row.css';

  let {
    children,
  }: {
    /** The cells: SubCell, or any inline content. */
    children: Snippet;
  } = $props();
</script>

<li class="vl-sub-row">{@render children()}</li>
