<script lang="ts">
  import type { Snippet } from 'svelte';
  import './prose.css';

  let {
    children,
  }: {
    /** Long-form reading: a reference document or specification. */
    children: Snippet;
  } = $props();
</script>

<article class="vl-prose">{@render children()}</article>
