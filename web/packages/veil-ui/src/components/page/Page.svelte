<script lang="ts">
  import type { Snippet } from 'svelte';
  import './page.css';

  let {
    width = 'column',
    children,
  }: {
    /** column: a reading page · wide: tables and list-and-detail · full: a board that takes the window. */
    width?: 'column' | 'wide' | 'full';
    children: Snippet;
  } = $props();
</script>

<main class="vl-page" data-width={width}>{@render children()}</main>
