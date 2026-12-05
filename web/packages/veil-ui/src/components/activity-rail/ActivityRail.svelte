<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Button } from '../button';
  import { Icon } from '../icon';
  import {
    ActivityRailControl,
    nextActivitySelection,
    type ActivityRailItem,
  } from './activity-rail-control.svelte';
  import './activity-rail.css';

  let {
    side = 'left',
    items,
    active = $bindable<string | null>(null),
    width = $bindable(260),
    minWidth = 200,
    maxWidth = 440,
    label,
    panelTitle,
    panelCount,
    headerActions,
    stripFooter,
    children,
  }: {
    side?: 'left' | 'right';
    items: readonly ActivityRailItem[];
    active?: string | null;
    width?: number;
    minWidth?: number;
    maxWidth?: number;
    label: string;
    panelTitle?: string;
    panelCount?: string | number | undefined;
    headerActions?: Snippet;
    stripFooter?: Snippet;
    children?: Snippet<[string]>;
  } = $props();

  const ctrl = new ActivityRailControl();
  const activeItem = $derived(active === null ? undefined : items.find((item) => item.id === active));
  const resolvedCount = $derived(panelCount ?? activeItem?.badge);
</script>

<aside class="vl-act" data-side={side} data-resizing={ctrl.resizing ? '' : undefined} aria-label={label}>
  <div class="vl-act-strip" role="toolbar" aria-orientation="vertical" aria-label={label}>
    {#each items as item (item.id)}
      {@const pressed = active === item.id}
      {@const tip = item.badge === undefined ? item.label : `${item.label} (${String(item.badge)})`}
      <button
        type="button"
        class="vl-act-tab"
        aria-label={tip}
        aria-pressed={pressed}
        title={tip}
        onclick={() => (active = nextActivitySelection(active, item.id))}
      >
        <Icon name={item.icon} />
        {#if item.badge !== undefined}
          <span class="vl-act-dot" aria-hidden="true"></span>
        {/if}
      </button>
    {/each}
    {#if stripFooter !== undefined}
      <div class="vl-act-strip-foot">{@render stripFooter()}</div>
    {/if}
  </div>

  {#if active !== null}
    <section
      class="vl-act-pane"
      style:--vl-act-pane-w={`${String(width)}px`}
      aria-label={panelTitle ?? activeItem?.label ?? label}
    >
      <header class="vl-act-pane-head">
        <span class="vl-act-pane-title-wrap">
          <span class="vl-act-pane-title">{panelTitle ?? activeItem?.label ?? ''}</span>
          {#if resolvedCount !== undefined}
            <span class="vl-act-pane-count">{String(resolvedCount)}</span>
          {/if}
        </span>
        <span class="vl-act-pane-acts">
          {#if headerActions !== undefined}{@render headerActions()}{/if}
          <Button variant="ghost" size="sm" icon="x" label="Close panel" onclick={() => (active = null)} />
        </span>
      </header>
      <div class="vl-act-pane-body">
        {#if children !== undefined}{@render children(active)}{/if}
      </div>
    </section>

    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      class="vl-act-handle"
      role="separator"
      tabindex="0"
      aria-orientation="vertical"
      aria-label={`Resize ${panelTitle ?? label}`}
      aria-valuemin={minWidth}
      aria-valuemax={maxWidth}
      aria-valuenow={width}
      onpointerdown={(event) => ctrl.startResize(event, side, width, minWidth, maxWidth, (next) => (width = next))}
      onkeydown={(event) => ctrl.onSeparatorKey(event, side, width, minWidth, maxWidth, (next) => (width = next))}
    ></div>
  {/if}
</aside>
