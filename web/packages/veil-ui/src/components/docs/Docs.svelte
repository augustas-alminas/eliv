<script module lang="ts">
  export interface Heading {
    readonly id: string;
    readonly label: string;
  }
</script>

<script lang="ts">
  import type { Snippet } from 'svelte';
  import './docs.css';

  let {
    outline,
    current,
    children,
  }: {
    outline: readonly Heading[];
    /** The section in view. */
    current?: string;
    children: Snippet;
  } = $props();
</script>

<div class="vl-docs">
  <div class="vl-docs-reading">{@render children()}</div>
  <nav class="vl-docs-outline" aria-label="On this page">
    <div class="vl-docs-outline-title">On this page</div>
    {#each outline as heading (heading.id)}
      <a class="vl-docs-link" href={`#${heading.id}`} aria-current={heading.id === current ? 'location' : undefined}>{heading.label}</a>
    {/each}
  </nav>
</div>
