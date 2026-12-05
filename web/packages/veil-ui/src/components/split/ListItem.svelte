<script lang="ts">
  import type { Snippet } from 'svelte';
  import { useSplit } from './split-control.svelte';
  import './list-item.css';

  let {
    title,
    side,
    current = false,
    dense = false,
    onselect,
    meta,
    actions,
  }: {
    /** Up to two lines before it ellipsizes. */
    title: string;
    /** A time or a count at the line's end. */
    side?: string | undefined;
    /** The record the detail shows. */
    current?: boolean;
    /** Tighter vertical rhythm for compact sidebar lists. */
    dense?: boolean;
    onselect: () => void;
    /** A quiet line under the title: a state, an id. */
    meta?: Snippet;
    /** Optional trailing row actions kept beside the select button. */
    actions?: Snippet;
  } = $props();

  const split = useSplit();
</script>

<li
  class="vl-list-entry"
  data-current={current ? '' : undefined}
  data-dense={dense ? '' : undefined}
  data-has-actions={actions !== undefined ? '' : undefined}
>
  <button
    class="vl-list-item"
    type="button"
    aria-current={current ? 'true' : undefined}
    onclick={() => {
      onselect();
      split?.showDetail();
    }}
  >
    <span class="vl-list-main">
      <span class="vl-list-title">{title}</span>
      {#if meta !== undefined}<span class="vl-list-meta">{@render meta()}</span>{/if}
    </span>
    {#if side !== undefined}<span class="vl-list-side">{side}</span>{/if}
  </button>
  {#if actions !== undefined}
    <div class="vl-list-actions">{@render actions()}</div>
  {/if}
</li>
