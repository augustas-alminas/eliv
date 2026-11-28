<script lang="ts">
  import type { Snippet } from 'svelte';
  import './turns.css';

  let {
    label,
    children,
  }: {
    /** "Turns 1–5" */
    label: string;
    children: Snippet;
  } = $props();
</script>

<ol class="vl-turns" aria-label={label}>{@render children()}</ol>
