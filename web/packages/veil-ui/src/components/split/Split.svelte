<script lang="ts">
  import { untrack, type Snippet } from 'svelte';
  import { Icon } from '../icon';
  import { provideSplit, SplitControl } from './split-control.svelte';
  import './split.css';

  let {
    label,
    back,
    listWidth,
    resizable = false,
    opened = false,
    list,
    detail,
  }: {
    /** What the list holds: "Runs", "Proposals". */
    label: string;
    /** The way back from a record on a narrow window: the list's name. */
    back: string;
    /** The list's width when the record's titles need more room ("minmax(280px, 32%)"). */
    listWidth?: string;
    /** A divider the reader can drag, or move with the arrow keys, to give the list or the record more room. */
    resizable?: boolean;
    /** The view shows a record its address names: a narrow window shows that record first, with the way back to the
     * list, and returns to the list when the address stops naming one (the record was removed). */
    opened?: boolean;
    list: Snippet;
    detail: Snippet;
  } = $props();

  const split = provideSplit(new SplitControl(untrack(() => opened) ? 'detail' : 'list'));
  let backButton = $state<HTMLButtonElement>();
  let listElement = $state<HTMLElement>();
  $effect(() => {
    if (listElement !== undefined) split.bindList(listElement);
  });
  // Only a change of the record named moves the pane: a press on the way back keeps the address and shows the list.
  $effect(() => {
    split.follow(opened);
  });
  let element = $state<HTMLElement>();
  $effect(() => {
    if (backButton !== undefined) split.bindBack(backButton);
  });
  $effect(() => {
    const stop = element !== undefined && resizable ? split.observe(element) : undefined;
    return () => stop?.();
  });
  const width = $derived(split.drawn === null ? listWidth : `${String(split.drawn)}px`);
</script>

<div
  class="vl-split"
  data-showing={split.showing}
  data-resizable={resizable ? '' : undefined}
  style:--vl-split-list-width={width}
  bind:this={element}
>
  <ul class="vl-split-list" aria-label={label} bind:this={listElement}>{@render list()}</ul>
  {#if resizable}
    <!-- A focusable separator is the window-splitter pattern, a widget in ARIA; Svelte's check reads the role as static. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      class="vl-split-handle"
      role="separator"
      aria-orientation="vertical"
      aria-label={`Resize ${label}`}
      aria-valuenow={split.drawn ?? split.shown}
      aria-valuemin={split.bounds.min}
      aria-valuemax={split.bounds.max}
      tabindex="0"
      onpointerdown={split.onpointerdown}
      onkeydown={split.onkeydown}
    ></div>
  {/if}
  <div class="vl-split-detail">
    <button class="vl-split-back" type="button" bind:this={backButton} onclick={() => split.back()}><Icon name="arrow-left" />{back}</button>
    {@render detail()}
  </div>
</div>
