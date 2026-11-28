<script lang="ts">
  import type { Snippet } from 'svelte';
  import './sub-cell.css';

  let {
    kind = 'plain',
    children,
  }: {
    /** title: the sub-row's name · meta: a quiet fact. */
    kind?: 'title' | 'meta' | 'plain';
    children: Snippet;
  } = $props();
</script>

<span class="vl-sub-cell" data-kind={kind}>{@render children()}</span>
