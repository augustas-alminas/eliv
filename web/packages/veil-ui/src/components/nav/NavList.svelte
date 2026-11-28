<script lang="ts">
  import type { Snippet } from 'svelte';
  import './nav-list.css';

  let {
    label,
    children,
  }: {
    /** A small heading over the places, when there is more than one list. */
    label?: string;
    children: Snippet;
  } = $props();
</script>

<div class="vl-nav-section">
  {#if label !== undefined}<div class="vl-nav-label">{label}</div>{/if}
  <ul class="vl-nav-list">{@render children()}</ul>
</div>
