<script lang="ts">
  import { Button, Icon, Search, Segmented, useToaster, type Segment } from 'veil-ui';
  import {
    activeCatalogNodes,
    areaLabelOf,
    groupCatalogNodes,
    groupCatalogNodesByArea,
    useWorkbench,
    type NodeDescriptor,
    type WorkflowPresetRecord,
  } from '$core';
  import NodePreviewCard from './NodePreviewCard.svelte';

  const DRAG_MIME = 'application/x-eliv-node-kind';
  const PRESET_DRAG_MIME = 'application/x-eliv-preset-id';
  const FLYOUT_W = 324;
  const FLYOUT_EST_H = 340;
  const GROUP_SEGMENTS: readonly Segment[] = [
    { value: 'area', label: 'Area' },
    { value: 'role', label: 'Role' },
    { value: 'presets', label: 'Presets' },
  ];

  let {
    disabled = false,
    onInsertNode,
    onInsertPreset,
  }: {
    disabled?: boolean;
    onInsertNode: (kind: string) => void;
    onInsertPreset?: (preset: WorkflowPresetRecord) => void;
  } = $props();

  const store = useWorkbench();
  const toaster = useToaster();
  let query = $state('');
  let groupBy = $state<'area' | 'role' | 'presets'>('area');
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

  const matchedPresets = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (q === '') return store.workflows.presets;
    return store.workflows.presets.filter(
      (p) => p.name.toLowerCase().includes(q) || p.description.toLowerCase().includes(q),
    );
  });

  function onPresetDragStart(event: DragEvent, preset: WorkflowPresetRecord): void {
    hovered = null;
    if (disabled || event.dataTransfer === null) return;
    event.dataTransfer.setData(PRESET_DRAG_MIME, preset.id);
    event.dataTransfer.effectAllowed = 'copy';
  }

  async function removePreset(preset: WorkflowPresetRecord): Promise<void> {
    try {
      await store.workflows.deletePreset(preset.id);
      toaster.show(`Deleted preset "${preset.name}"`);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Failed to delete preset');
    }
  }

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
        if (v === 'area' || v === 'role' || v === 'presets') {
          hovered = null;
          groupBy = v;
        }
      }}
    />
  </div>

  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="eliv-wf-drawer-scroll" onpointerleave={() => (hovered = null)} onscroll={() => (hovered = null)}>
    {#if groupBy === 'presets'}
      {#if matchedPresets.length === 0}
        <p class="eliv-wf-sub eliv-wf-pad-sm">
          {store.workflows.presets.length === 0
            ? 'No presets saved yet. Select one or more nodes on the canvas and click Save preset.'
            : 'No matching presets.'}
        </p>
      {:else}
        <div class="eliv-wf-lib-items">
          {#each matchedPresets as preset (preset.id)}
            <div class="eliv-wf-row">
              <button
                type="button"
                class="eliv-wf-lib-row"
                draggable={!disabled}
                {disabled}
                ondragstart={(e) => onPresetDragStart(e, preset)}
                onclick={() => onInsertPreset?.(preset)}
              >
                <span class="eliv-wf-lib-row-label">{preset.name}</span>
                <span class="eliv-wf-lib-row-tail">
                  <span class="eliv-wf-lib-row-sub">
                    {`${String(preset.nodes.length)} ${preset.nodes.length === 1 ? 'node' : 'nodes'}`}
                  </span>
                  {#if !disabled}
                    <span class="eliv-wf-lib-row-add" aria-hidden="true"><Icon name="plus" /></span>
                  {/if}
                </span>
              </button>
              <Button
                variant="ghost"
                size="sm"
                icon="trash"
                label={`Delete preset ${preset.name}`}
                onclick={() => void removePreset(preset)}
              />
            </div>
          {/each}
        </div>
      {/if}
    {:else if sections.length === 0}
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
