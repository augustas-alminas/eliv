<script lang="ts">
  import type { Snippet } from 'svelte';
  import './timeline.css';

  let { label, children }: { label: string; children: Snippet } = $props();
</script>

<ol class="vl-timeline" aria-label={label}>{@render children()}</ol>
