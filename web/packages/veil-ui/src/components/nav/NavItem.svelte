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
    href: string;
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

<li>
  <a
    class="vl-nav-item"
    {href}
    aria-current={current ? 'page' : undefined}
    onclick={(event) => {
      onclick?.(event);
      frame?.close();
    }}
  >
    <Icon name={icon} />
    <span class="vl-nav-item-label">{@render children()}</span>
    {#if end !== undefined}{@render end()}{/if}
  </a>
</li>
