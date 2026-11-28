<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Kbd } from '../kbd';
  import { TooltipControl } from './tooltip-control.svelte';
  import './tooltip.css';

  let {
    text,
    keys,
    mono = false,
    children,
  }: {
    /** A few words: what an icon button does, a hash in full, the exact time behind a relative one. */
    text: string;
    /** The trigger's own key, shown after the words: ['R']. */
    keys?: readonly string[];
    /** The words are an identifier, copied or matched character by character: a hash in full. */
    mono?: boolean;
    /** The trigger. It receives the tip's id: reference it with aria-describedby when the tip adds to the trigger's
     * name. An icon button whose label is these same words leaves it unreferenced, or it is announced twice. */
    children: Snippet<[string]>;
  } = $props();

  const id = $props.id();
  const tooltip = new TooltipControl();
</script>

<span class="vl-tooltip-anchor" {@attach tooltip.attach}>
  {@render children(id)}
  <span class="vl-tooltip" {id} role="tooltip" popover="manual" data-mono={mono ? '' : undefined} bind:this={tooltip.tip}>
    {text}{#if keys !== undefined}<Kbd {keys} />{/if}
  </span>
</span>
