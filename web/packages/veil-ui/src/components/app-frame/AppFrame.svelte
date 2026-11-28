<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Frame, provideFrame } from './frame.svelte';
  import './app-frame.css';

  let {
    nav,
    children,
  }: {
    /** The sidebar of places: a Nav. */
    nav: Snippet;
    children: Snippet;
  } = $props();

  const id = $props.id();
  const frame = provideFrame(new Frame(id));
</script>

<svelte:window onkeydown={frame.onkeydown} />

<div class="vl-app" data-nav-open={frame.open ? '' : undefined}>
  <div class="vl-app-side">{@render nav()}</div>
  {#if frame.open}<button class="vl-app-scrim" type="button" tabindex="-1" aria-label="Hide navigation" onclick={() => frame.close()}></button>{/if}
  <div class="vl-app-main">{@render children()}</div>
</div>
