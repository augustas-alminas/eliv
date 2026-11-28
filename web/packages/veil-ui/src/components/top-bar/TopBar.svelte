<script module lang="ts">
  export interface Crumb {
    readonly label: string;
    /** Absent on the last crumb, the place on screen. */
    readonly href?: string;
  }
</script>

<script lang="ts">
  import type { Snippet } from 'svelte';
  import { useFrame } from '../app-frame/frame.svelte';
  import { Icon } from '../icon';
  import './top-bar.css';

  let {
    crumbs,
    end,
  }: {
    crumbs: readonly Crumb[];
    /** The view's own controls: a theme choice, a search. */
    end?: Snippet;
  } = $props();

  const frame = useFrame();
  let toggle = $state<HTMLButtonElement>();
  $effect(() => {
    if (toggle !== undefined) frame?.bindToggle(toggle);
  });
</script>

<header class="vl-top-bar">
  {#if frame !== undefined}
    <button
      class="vl-top-bar-toggle"
      type="button"
      aria-label="Show navigation"
      aria-controls={frame.navId}
      aria-expanded={frame.open}
      bind:this={toggle}
      onclick={() => frame.toggle()}><Icon name="menu" /></button
    >
  {/if}
  <nav class="vl-crumbs" aria-label="Breadcrumb">
    <ol class="vl-crumbs-list">
      {#each crumbs as crumb, index (index)}
        {#if index > 0}<li class="vl-crumbs-sep" aria-hidden="true">/</li>{/if}
        {#if crumb.href !== undefined && index < crumbs.length - 1}
          <li><a class="vl-crumbs-link" href={crumb.href}>{crumb.label}</a></li>
        {:else}
          <li class="vl-crumbs-here" aria-current="page">{crumb.label}</li>
        {/if}
      {/each}
    </ol>
  </nav>
  {#if end !== undefined}<div class="vl-top-bar-end">{@render end()}</div>{/if}
</header>
