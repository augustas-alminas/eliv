<script lang="ts">
  import type { Snippet } from 'svelte';
  import './steps.css';

  let {
    label,
    children,
  }: {
    /** What the steps are of: "Setup", "Update check". */
    label: string;
    children: Snippet;
  } = $props();
</script>

<ol class="vl-steps" aria-label={label}>{@render children()}</ol>
