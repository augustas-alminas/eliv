<script lang="ts">
  import type { Snippet } from 'svelte';
  import './detail-head.css';

  let {
    title,
    meta,
    id,
    actions,
  }: {
    title: string;
    /** Where the record came from: its id, its time, its source. */
    meta?: string;
    id?: string;
    actions?: Snippet;
  } = $props();
</script>

<div class="vl-detail-head">
  <div class="vl-detail-head-main">
    <h2 class="vl-detail-title" {id}>{title}</h2>
    {#if meta !== undefined}<p class="vl-detail-meta">{meta}</p>{/if}
  </div>
  {#if actions !== undefined}<div class="vl-detail-actions">{@render actions()}</div>{/if}
</div>
