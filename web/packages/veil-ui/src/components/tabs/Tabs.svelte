<script module lang="ts">
  export interface TabItem {
    readonly value: string;
    readonly label: string;
    /** A count beside the label. */
    readonly count?: number;
  }
</script>

<script lang="ts">
  import type { Snippet } from 'svelte';
  import { onTabKey } from './keys';
  import './tabs.css';

  let {
    value = $bindable(''),
    tabs,
    label,
    children,
  }: {
    value?: string;
    tabs: readonly TabItem[];
    /** What the views are of. Tabs are a page's own views, never navigation between places. */
    label: string;
    /** The panel for the selected view: `children(value)`. */
    children: Snippet<[string]>;
  } = $props();

  const id = $props.id();
  const values = $derived(tabs.map((tab) => tab.value));
</script>

<div class="vl-tabs" role="tablist" aria-label={label} tabindex="-1" onkeydown={(event) => onTabKey(event, values, value, (next) => (value = next))}>
  {#each tabs as tab (tab.value)}
    <button
      class="vl-tab"
      type="button"
      role="tab"
      id={`${id}-${tab.value}`}
      data-value={tab.value}
      aria-selected={value === tab.value}
      aria-controls={`${id}-panel`}
      tabindex={value === tab.value ? 0 : -1}
      onclick={() => (value = tab.value)}
    >
      {tab.label}{#if tab.count !== undefined}<span class="vl-tab-count">{tab.count}</span>{/if}
    </button>
  {/each}
</div>
<div class="vl-tab-panel" role="tabpanel" id={`${id}-panel`} aria-labelledby={`${id}-${value}`} tabindex="0">
  {@render children(value)}
</div>
