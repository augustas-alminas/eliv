<script lang="ts">
  import type { Snippet } from 'svelte';
  import { useSplit } from './split-control.svelte';
  import './list-item.css';

  let {
    title,
    side,
    current = false,
    onselect,
    meta,
  }: {
    /** Up to two lines before it ellipsizes. */
    title: string;
    /** A time or a count at the line's end. */
    side?: string | undefined;
    /** The record the detail shows. */
    current?: boolean;
    onselect: () => void;
    /** A quiet line under the title: a state, an id. */
    meta?: Snippet;
  } = $props();

  const split = useSplit();
</script>

<li>
  <button
    class="vl-list-item"
    type="button"
    aria-current={current ? 'true' : undefined}
    onclick={() => {
      onselect();
      split?.showDetail();
    }}
  >
    <span class="vl-list-title">{title}</span>
    {#if side !== undefined}<span class="vl-list-side">{side}</span>{/if}
    {#if meta !== undefined}<span class="vl-list-meta">{@render meta()}</span>{/if}
  </button>
</li>
