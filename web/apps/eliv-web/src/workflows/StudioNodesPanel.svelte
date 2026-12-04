<script lang="ts">
  import { Button, Icon, Search } from 'veil-ui';
  import { groupCatalogNodes, useWorkbench, type NodeDescriptor } from '$core';
  import NodePreviewCard from './NodePreviewCard.svelte';

  const DRAG_MIME = 'application/x-eliv-node-kind';
  const FLYOUT_W = 324;
  const FLYOUT_EST_H = 340;

  let {
    disabled = false,
    onInsertNode,
    onCollapse,
  }: {
    disabled?: boolean;
    onInsertNode: (kind: string) => void;
    onCollapse: () => void;
  } = $props();

  const store = useWorkbench();
  let query = $state('');
  let collapsedCats = $state<ReadonlySet<string>>(new Set());
  let hovered = $state<{
    readonly desc: NodeDescriptor;
    readonly left: number;
    readonly top: number;
  } | null>(null);

  const availableNodes = $derived(
    (store.workflows.catalog?.nodes ?? []).filter((n) => n.kind !== 'subgraph.input' && n.kind !== 'subgraph.output'),
  );

  const groupedNodes = $derived.by(() => {
    const q = query.trim().toLowerCase();
    const matched =
      q === ''
        ? availableNodes
        : availableNodes.filter(
            (desc) =>
              desc.label.toLowerCase().includes(q) ||
              desc.kind.toLowerCase().includes(q) ||
              desc.category.toLowerCase().includes(q) ||
              (desc.subcategory?.toLowerCase().includes(q) ?? false) ||
              desc.description.toLowerCase().includes(q),
          );
    return groupCatalogNodes(matched);
  });

  const allCollapsed = $derived(
    groupedNodes.length > 0 && groupedNodes.every((group) => collapsedCats.has(group.category)),
  );

  function toggleCategory(cat: string): void {
    const next = new Set(collapsedCats);
    if (next.has(cat)) next.delete(cat);
    else next.add(cat);
    collapsedCats = next;
  }

  function toggleAllCategories(): void {
    collapsedCats = allCollapsed ? new Set() : new Set(groupedNodes.map((g) => g.category));
  }

  function showPreview(desc: NodeDescriptor, target: HTMLElement): void {
    const rowRect = target.getBoundingClientRect();
    const drawerRect = target.closest('.eliv-wf-studio-drawer')?.getBoundingClientRect();
    const anchorRight = drawerRect?.right ?? rowRect.right;
    const left = Math.max(12, Math.min(globalThis.innerWidth - FLYOUT_W - 12, Math.round(anchorRight + 10)));
    const top = Math.max(12, Math.min(globalThis.innerHeight - FLYOUT_EST_H - 12, Math.round(rowRect.top - 10)));
    hovered = { desc, left, top };
  }

  function hidePreview(): void {
    hovered = null;
  }

  function onDragStart(event: DragEvent, desc: NodeDescriptor): void {
    hidePreview();
    if (disabled || event.dataTransfer === null) return;
    event.dataTransfer.setData(DRAG_MIME, desc.kind);
    event.dataTransfer.effectAllowed = 'copy';
  }
</script>

<header class="eliv-wf-studio-drawer-head">
  <div class="eliv-wf-studio-drawer-title-wrap">
    <span class="eliv-wf-inspector-title">Nodes</span>
    <span class="eliv-wf-count">{String(availableNodes.length)}</span>
  </div>
  <div class="eliv-wf-studio-drawer-actions">
    {#if query.trim() === '' && groupedNodes.length > 1}
      <Button
        variant="ghost"
        size="sm"
        icon="fold"
        label={allCollapsed ? 'Expand all categories' : 'Collapse all categories'}
        onclick={toggleAllCategories}
      />
    {/if}
    <Button variant="ghost" size="sm" icon="x" label="Collapse sidebar" onclick={onCollapse} />
  </div>
</header>

<div class="eliv-wf-studio-drawer-search">
  <Search bind:value={query} label="Search nodes" placeholder="Search nodes…" />
</div>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="eliv-wf-studio-drawer-body" onpointerleave={hidePreview} onscroll={hidePreview}>
  {#if groupedNodes.length === 0}
    <p class="eliv-wf-sub" style:padding="8px">No matching nodes.</p>
  {:else}
    {#each groupedNodes as group (group.category)}
      {@const isCollapsed = query.trim() === '' && collapsedCats.has(group.category)}
      <div class="eliv-wf-lib-group">
        <button
          type="button"
          class="eliv-wf-lib-cat"
          data-cat={group.category}
          aria-expanded={!isCollapsed}
          onpointerenter={hidePreview}
          onclick={() => toggleCategory(group.category)}
        >
          <span class="eliv-wf-browser-cat-lead">
            <Icon name={isCollapsed ? 'chevron-right' : 'chevron-down'} />
            <span class="eliv-wf-browser-cat-bar"></span>
            <span class="eliv-wf-lib-cat-name">{group.category}</span>
          </span>
          <span class="eliv-wf-count">{String(group.nodes.length)}</span>
        </button>

        {#if !isCollapsed}
          <div class="eliv-wf-lib-items">
            {#each group.nodes as desc (desc.kind)}
              <button
                type="button"
                class="eliv-wf-lib-row"
                data-active={hovered?.desc.kind === desc.kind ? '' : undefined}
                draggable={!disabled}
                {disabled}
                onpointerenter={(e) => showPreview(desc, e.currentTarget)}
                onfocus={(e) => showPreview(desc, e.currentTarget)}
                onblur={hidePreview}
                ondragstart={(e) => onDragStart(e, desc)}
                onclick={() => onInsertNode(desc.kind)}
              >
                <span class="eliv-wf-lib-row-label">{desc.label}</span>
                <span class="eliv-wf-lib-row-tail">
                  {#if desc.subcategory !== undefined && desc.subcategory !== null}
                    <span class="eliv-wf-lib-row-sub">{desc.subcategory}</span>
                  {/if}
                  {#if !disabled}
                    <span class="eliv-wf-lib-row-add" aria-hidden="true"><Icon name="plus" /></span>
                  {/if}
                </span>
              </button>
            {/each}
          </div>
        {/if}
      </div>
    {/each}
  {/if}
</div>

{#if hovered !== null}
  <div
    class="eliv-wf-lib-flyout"
    role="tooltip"
    style:left={`${String(hovered.left)}px`}
    style:top={`${String(hovered.top)}px`}
  >
    <NodePreviewCard node={hovered.desc} catalog={store.workflows.catalog} variant="popover" />
  </div>
{/if}
