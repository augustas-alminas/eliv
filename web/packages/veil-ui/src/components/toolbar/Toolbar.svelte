<script lang="ts">
  import type { Snippet } from 'svelte';
  import './toolbar.css';

  let {
    label,
    children,
    end,
  }: {
    /** What the controls act on ("Filter runs"). */
    label: string;
    children: Snippet;
    end?: Snippet;
  } = $props();
</script>

<div class="vl-toolbar" role="toolbar" aria-label={label}>
  {@render children()}
  {#if end !== undefined}<div class="vl-toolbar-end">{@render end()}</div>{/if}
</div>
