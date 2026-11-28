<script lang="ts">
  import type { Snippet } from 'svelte';
  import './tag.css';

  let {
    face = 'mono',
    children,
  }: {
    /** mono for an identifier or a version, ui for a name or a word. */
    face?: 'mono' | 'ui';
    children: Snippet;
  } = $props();
</script>

<span class="vl-tag" data-face={face}>{@render children()}</span>
