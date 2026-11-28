<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Button } from '../button';
  import './selection-bar.css';

  let {
    count,
    noun = 'selected',
    onclear,
    children,
  }: {
    /** How many rows are chosen. */
    count: number;
    /** What the count is of: "3 sessions selected". */
    noun?: string;
    onclear: () => void;
    /** The bulk acts, the main one last. */
    children: Snippet;
  } = $props();
</script>

<!-- A selection bar: over a table while rows are chosen, the count, the bulk acts, and a way to clear. -->
<div class="vl-selection-bar" role="region" aria-label="Selection">
  <span class="vl-selection-count" aria-live="polite">{count} {noun}</span>
  <Button variant="ghost" size="sm" onclick={onclear}>Clear selection</Button>
  <div class="vl-selection-acts">{@render children()}</div>
</div>
