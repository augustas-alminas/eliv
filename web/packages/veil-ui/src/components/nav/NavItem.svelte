<script lang="ts">
  import type { Snippet } from 'svelte';
  import { useFrame } from '../app-frame/frame.svelte';
  import { Icon, type IconName } from '../icon';
  import './nav-item.css';

  let {
    href,
    icon,
    current = false,
    onclick,
    children,
    end,
  }: {
    /** Destination URL; omit to render a view-switching button with the same NavItem styling. */
    href?: string;
    icon: IconName;
    /** The place on screen now. */
    current?: boolean;
    onclick?: (event: MouseEvent) => void;
    children: Snippet;
    /** A count or a state at the item's end: a Badge or a Status. */
    end?: Snippet;
  } = $props();

  const frame = useFrame();
</script>

{#snippet inner()}
  <Icon name={icon} />
  <span class="vl-nav-item-label">{@render children()}</span>
  {#if end !== undefined}{@render end()}{/if}
{/snippet}

<li>
  {#if href !== undefined}
    <a
      class="vl-nav-item"
      {href}
      aria-current={current ? 'page' : undefined}
      onclick={(event) => {
        onclick?.(event);
        frame?.close();
      }}
    >{@render inner()}</a>
  {:else}
    <button
      class="vl-nav-item"
      type="button"
      aria-current={current ? 'page' : undefined}
      onclick={(event) => {
        onclick?.(event);
        frame?.close();
      }}
    >{@render inner()}</button>
  {/if}
</li>
