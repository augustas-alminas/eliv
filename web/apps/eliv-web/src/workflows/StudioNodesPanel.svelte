<script lang="ts">
  import { Icon, Search, Segmented, type Segment } from 'veil-ui';
  import {
    activeCatalogNodes,
    areaLabelOf,
    groupCatalogNodes,
    groupCatalogNodesByArea,
    useWorkbench,
    type NodeDescriptor,
  } from '$core';
  import NodePreviewCard from './NodePreviewCard.svelte';

  const DRAG_MIME = 'application/x-eliv-node-kind';
  const FLYOUT_W = 324;
  const FLYOUT_EST_H = 340;
  const GROUP_SEGMENTS: readonly Segment[] = [
    { value: 'area', label: 'By Area' },
    { value: 'role', label: 'By Role' },
  ];

  let {
    disabled = false,
    onInsertNode,
  }: {
    disabled?: boolean;
    onInsertNode: (kind: string) => void;
  } = $props();

  const store = useWorkbench();
  let query = $state('');
  let groupBy = $state<'area' | 'role'>('area');
  let collapsed = $state<ReadonlySet<string>>(new Set());
  let hovered = $state<{
    readonly desc: NodeDescriptor;
    readonly left: number;
    readonly top: number;
  } | null>(null);

  const availableNodes = $derived(activeCatalogNodes(store.workflows.catalog));

  const matchedNodes = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (q === '') return availableNodes;
    return availableNodes.filter(
      (desc) =>
        desc.label.toLowerCase().includes(q) ||
        desc.kind.toLowerCase().includes(q) ||
        desc.category.toLowerCase().includes(q) ||
        areaLabelOf(desc).toLowerCase().includes(q) ||
        desc.description.toLowerCase().includes(q),
    );
  });

  const sections = $derived.by((): readonly { readonly title: string; readonly nodes: readonly NodeDescriptor[] }[] => {
    if (groupBy === 'area') {
      return groupCatalogNodesByArea(matchedNodes).map((g) => ({ title: g.area, nodes: g.nodes }));
    }
    return groupCatalogNodes(matchedNodes).map((g) => ({ title: g.category, nodes: g.nodes }));
  });

  function toggleSection(title: string): void {
    const next = new Set(collapsed);
    if (next.has(title)) next.delete(title);
    else next.add(title);
    collapsed = next;
  }

  function showPreview(desc: NodeDescriptor, target: HTMLElement): void {
    const rowRect = target.getBoundingClientRect();
    const drawerRect = target.closest('.vl-act-pane')?.getBoundingClientRect();
    const anchorRight = drawerRect?.right ?? rowRect.right;
    const left = Math.max(12, Math.min(globalThis.innerWidth - FLYOUT_W - 12, Math.round(anchorRight + 10)));
    const top = Math.max(12, Math.min(globalThis.innerHeight - FLYOUT_EST_H - 12, Math.round(rowRect.top - 10)));
    hovered = { desc, left, top };
  }

  function onDragStart(event: DragEvent, desc: NodeDescriptor): void {
    hovered = null;
    if (disabled || event.dataTransfer === null) return;
    event.dataTransfer.setData(DRAG_MIME, desc.kind);
    event.dataTransfer.effectAllowed = 'copy';
  }
</script>

<div class="eliv-wf-drawer-pane">
  <div class="eliv-wf-drawer-search">
    <Search bind:value={query} quiet label="Search nodes" placeholder="Search" />
  </div>
  <div class="eliv-wf-drawer-pivot">
    <Segmented
      label="Group nodes"
      size="sm"
      full
      value={groupBy}
      segments={GROUP_SEGMENTS}
      onchange={(v) => {
        if (v === 'area' || v === 'role') groupBy = v;
      }}
    />
  </div>

  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="eliv-wf-drawer-scroll" onpointerleave={() => (hovered = null)} onscroll={() => (hovered = null)}>
    {#if sections.length === 0}
      <p class="eliv-wf-sub eliv-wf-pad-sm">No matching nodes.</p>
    {:else}
      {#each sections as sec (sec.title)}
        {@const isCollapsed = query.trim() === '' && collapsed.has(sec.title)}
        <div class="eliv-wf-lib-group">
          <button
            type="button"
            class="eliv-wf-lib-cat"
            aria-expanded={!isCollapsed}
            onpointerenter={() => (hovered = null)}
            onclick={() => toggleSection(sec.title)}
          >
            <span class="eliv-wf-browser-cat-lead">
              <Icon name={isCollapsed ? 'chevron-right' : 'chevron-down'} />
              <span class="eliv-wf-lib-cat-name">{sec.title}</span>
            </span>
            <span class="eliv-wf-count">{String(sec.nodes.length)}</span>
          </button>

          {#if !isCollapsed}
            <div class="eliv-wf-lib-items">
              {#each sec.nodes as desc (desc.kind)}
                <button
                  type="button"
                  class="eliv-wf-lib-row"
                  data-active={hovered?.desc.kind === desc.kind ? '' : undefined}
                  draggable={!disabled}
                  {disabled}
                  onpointerenter={(e) => showPreview(desc, e.currentTarget)}
                  onfocus={(e) => showPreview(desc, e.currentTarget)}
                  onblur={() => (hovered = null)}
                  ondragstart={(e) => onDragStart(e, desc)}
                  onclick={() => onInsertNode(desc.kind)}
                >
                  <span class="eliv-wf-lib-row-label">{desc.label}</span>
                  <span class="eliv-wf-lib-row-tail">
                    <span class="eliv-wf-lib-row-sub">
                      {groupBy === 'area' ? desc.category : areaLabelOf(desc)}
                    </span>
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
