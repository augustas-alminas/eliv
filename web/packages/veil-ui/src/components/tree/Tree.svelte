<script lang="ts">
  import Icon from '../icon/Icon.svelte';
  import type { TreeItem } from './tree';
  import { TreeControl } from './tree-control.svelte';
  import './tree.css';

  let {
    label,
    items,
    open = $bindable([]),
    selected = $bindable(),
    mono = false,
    onselect,
  }: {
    /** What the tree holds, for a screen reader: "Files in the workspace". */
    label: string;
    items: readonly TreeItem[];
    /** The open branches' ids. */
    open?: readonly string[];
    /** The chosen row's id. The arrow keys move focus without choosing; Enter, Space or a click chooses. */
    selected?: string | undefined;
    /** The labels are paths or identifiers. */
    mono?: boolean;
    onselect?: (id: string) => void;
  } = $props();

  const tree = new TreeControl({
    items: () => items,
    open: () => open,
    setOpen: (next) => (open = next),
    selected: () => selected,
    choose: (id) => {
      selected = id;
      onselect?.(id);
    },
  });
</script>

<div
  class="vl-tree"
  role="tree"
  aria-label={label}
  data-mono={mono ? '' : undefined}
  bind:this={tree.root}
  onfocusin={() => tree.enter()}
  onfocusout={(event) => tree.leave(event)}
>
  {#each tree.rows as row (row.item.id)}
    {@const isOpen = row.branch && tree.openSet.has(row.item.id)}
    <div
      class="vl-tree-row"
      role="treeitem"
      tabindex={row.item.id === tree.current ? 0 : -1}
      aria-level={row.level}
      aria-setsize={row.setSize}
      aria-posinset={row.position}
      aria-expanded={row.branch ? isOpen : undefined}
      aria-selected={row.item.id === selected}
      data-id={row.item.id}
      style:--vl-tree-level={row.level - 1}
      onclick={() => tree.choose(row)}
      onkeydown={(event) => tree.onKey(event, row)}
      onfocus={() => (tree.focused = row.item.id)}
    >
      <span class="vl-tree-guides" aria-hidden="true"></span>
      <span class="vl-tree-toggle" aria-hidden="true">
        {#if row.branch}<Icon name={isOpen ? 'chevron-down' : 'chevron-right'} />{/if}
      </span>
      {#if row.item.icon !== undefined}<Icon name={row.item.icon} />{/if}
      <span class="vl-tree-label">{row.item.label}</span>
      {#if row.item.meta !== undefined}<span class="vl-tree-meta">{row.item.meta}</span>{/if}
    </div>
  {/each}
</div>
