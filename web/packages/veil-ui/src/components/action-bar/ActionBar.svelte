<script lang="ts">
  import type { Snippet } from 'svelte';
  import './action-bar.css';

  let {
    label,
    children,
    end,
  }: {
    /** "Save changes" */
    label: string;
    children: Snippet;
    /** The deciding act, last. */
    end: Snippet;
  } = $props();
</script>

<div class="vl-action-bar" role="group" aria-label={label}>
  {@render children()}
  <div class="vl-action-bar-end">{@render end()}</div>
</div>
