<script lang="ts">
  import type { Snippet } from 'svelte';
  import { useFrame } from '../app-frame/frame.svelte';
  import './nav.css';

  let {
    title,
    sub,
    mark,
    label,
    children,
    foot,
  }: {
    /** The app's name. */
    title: string;
    /** What this instance is: "ELIV · localhost". */
    sub?: string;
    /** Two letters on the app's square mark. */
    mark: string;
    /** The landmark's name; the app's name by default. */
    label?: string;
    children: Snippet;
    /** The frame's foot: the app's own state, quietly. */
    foot?: Snippet;
  } = $props();

  const frame = useFrame();
  let element = $state<HTMLElement>();
  $effect(() => {
    if (element !== undefined) frame?.bindNav(element);
  });
</script>

<nav class="vl-nav" id={frame?.navId} aria-label={label ?? title} bind:this={element}>
  <div class="vl-nav-head">
    <span class="vl-nav-mark" aria-hidden="true">{mark}</span>
    <div>
      <div class="vl-nav-title">{title}</div>
      {#if sub !== undefined}<div class="vl-nav-sub">{sub}</div>{/if}
    </div>
  </div>
  {@render children()}
  {#if foot !== undefined}<div class="vl-nav-foot">{@render foot()}</div>{/if}
</nav>
