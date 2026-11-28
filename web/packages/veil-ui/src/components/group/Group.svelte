<script lang="ts">
  import type { Snippet } from 'svelte';
  import './group.css';

  let {
    title,
    note,
    level = 2,
    actions,
    children,
  }: {
    /** A small uppercase heading: what the rows below have in common. */
    title: string;
    /** A count or a quiet fact beside the heading. */
    note?: string | undefined;
    level?: 2 | 3;
    actions?: Snippet;
    children: Snippet;
  } = $props();

  const id = $props.id();
</script>

<section class="vl-group" aria-labelledby={id}>
  <div class="vl-group-head">
    <svelte:element this={`h${level}`} class="vl-group-title" {id}>{title}</svelte:element>
    {#if note !== undefined}<span class="vl-group-note">{note}</span>{/if}
    {#if actions !== undefined}<div class="vl-group-actions">{@render actions()}</div>{/if}
  </div>
  {@render children()}
</section>
