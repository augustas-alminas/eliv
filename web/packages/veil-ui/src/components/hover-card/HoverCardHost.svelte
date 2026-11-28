<script lang="ts">
  import type { Snippet } from 'svelte';
  import { HoverCardCoordinator, provideHoverCard } from './hover-card-control.svelte';
  import './hover-card.css';

  let {
    children,
  }: {
    /** The app: anything inside can trigger the single shared hover surface through useHoverCard(). */
    children: Snippet;
  } = $props();

  const coordinator = provideHoverCard(new HoverCardCoordinator());

  $effect(() => () => {
    coordinator.dispose();
  });
</script>

{@render children()}

<div
  class="vl-hover-card"
  popover="manual"
  role="region"
  aria-label="Preview"
  bind:this={coordinator.surface}
  onpointerenter={() => coordinator.hold()}
  onpointerleave={() => coordinator.leave()}
>
  {#if coordinator.active !== null}
    {@render coordinator.active.render()}
  {/if}
</div>
