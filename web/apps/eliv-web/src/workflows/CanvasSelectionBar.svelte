<script lang="ts">
  import { Button, Popover } from 'veil-ui';
  import {
    DEFAULT_NODE_WIDTH,
    NODE_COLOR_PALETTE,
    normalizeNodeColorKey,
    type GraphNode,
    type NodeGroup,
    type WorkflowCatalogSnapshot,
    type WorkflowGraph,
  } from '$core';
  import type { CanvasControl } from './canvas-control.svelte';

  let {
    graph,
    catalog,
    ctrl,
    stageWidth,
    onChange,
    onOpenInfo,
    onEnterSubgraph,
  }: {
    graph: WorkflowGraph;
    catalog: WorkflowCatalogSnapshot | null;
    ctrl: CanvasControl;
    stageWidth: number;
    onChange: (next: WorkflowGraph) => void;
    onOpenInfo?: (() => void) | undefined;
    onEnterSubgraph?: ((nodeId: string) => void) | undefined;
  } = $props();

  const primaryNode = $derived<GraphNode | null>(
    ctrl.primaryNodeId === null ? null : (graph.nodes.find((n) => n.id === ctrl.primaryNodeId) ?? null),
  );
  const primaryGroup = $derived<NodeGroup | null>(
    ctrl.primaryGroupId === null ? null : (graph.groups.find((g) => g.id === ctrl.primaryGroupId) ?? null),
  );
  const activeColorKey = $derived(normalizeNodeColorKey(primaryNode?.color ?? primaryGroup?.color ?? null));

  const anchor = $derived.by(() => {
    let minX = Number.POSITIVE_INFINITY;
    let minY = Number.POSITIVE_INFINITY;
    let maxX = Number.NEGATIVE_INFINITY;
    for (const n of graph.nodes) {
      if (!ctrl.selectedNodes.has(n.id)) continue;
      minX = Math.min(minX, n.ui.x);
      minY = Math.min(minY, n.ui.y);
      maxX = Math.max(maxX, n.ui.x + (n.ui.width ?? DEFAULT_NODE_WIDTH));
    }
    for (const g of graph.groups) {
      if (!ctrl.selectedGroups.has(g.id)) continue;
      minX = Math.min(minX, g.x);
      minY = Math.min(minY, g.y);
      maxX = Math.max(maxX, g.x + g.width);
    }
    if (!Number.isFinite(minX)) return null;
    const cx = ctrl.viewport.panX + ((minX + maxX) / 2) * ctrl.viewport.zoom;
    const topY = ctrl.viewport.panY + minY * ctrl.viewport.zoom - 12;
    const clampedX = Math.max(170, Math.min(Math.max(170, stageWidth - 170), cx));
    const clampedY = Math.max(46, topY);
    return { x: clampedX, y: clampedY };
  });
</script>

{#if anchor !== null && (ctrl.selectedNodes.size > 0 || ctrl.selectedGroups.size > 0)}
  <div
    class="eliv-wf-float-bar"
    style:left={`${String(anchor.x)}px`}
    style:top={`${String(anchor.y)}px`}
    role="toolbar"
    aria-label="Selection actions"
    tabindex="-1"
    onpointerdown={(e) => e.stopPropagation()}
  >
    <Button
      variant="ghost"
      size="sm"
      icon="trash"
      label="Delete selection (Del)"
      onclick={() => ctrl.deleteSelection(graph, onChange)}
    />
    <div class="eliv-wf-float-sep"></div>
    <Button
      variant="ghost"
      size="sm"
      icon="info"
      label="Inspect node"
      onclick={() => onOpenInfo?.()}
    />
    <Popover label="Node color" icon="tag" words={false} variant="ghost" size="sm">
      {#snippet children(close)}
        <div class="eliv-wf-color-grid">
          {#each NODE_COLOR_PALETTE as item (item.id ?? 'default')}
            <button
              type="button"
              class="eliv-wf-swatch"
              data-active={activeColorKey === item.id ? '' : undefined}
              title={item.label}
              aria-label={item.label}
              onclick={() => {
                ctrl.applyColor(graph, item.id, onChange);
                close();
              }}
            >
              <span class="eliv-wf-swatch-dot" style:background={item.swatch}></span>
            </button>
          {/each}
        </div>
      {/snippet}
    </Popover>

    {#if ctrl.selectedNodes.size >= 2}
      <Button
        variant="ghost"
        size="sm"
        icon="box"
        onclick={() => ctrl.packSubgraph(graph, catalog, onChange)}
      >Subgraph</Button>
      <Button
        variant="ghost"
        size="sm"
        icon="layers"
        onclick={() => ctrl.groupSelection(graph, onChange)}
      >Group</Button>
    {:else if primaryNode?.kind === 'workflow.subgraph'}
      <Button variant="ghost" size="sm" icon="external" onclick={() => onEnterSubgraph?.(primaryNode.id)}>
        Enter
      </Button>
      <Button variant="ghost" size="sm" icon="fold" onclick={() => ctrl.unpackSelectedSubgraph(graph, onChange)}>
        Unpack
      </Button>
    {/if}

    <div class="eliv-wf-float-sep"></div>
    <Button
      variant={(primaryNode?.state ?? primaryGroup?.state) === 'bypass' ? 'secondary' : 'ghost'}
      size="sm"
      onclick={() =>
        ctrl.applyState(graph, (primaryNode?.state ?? primaryGroup?.state) === 'bypass' ? 'normal' : 'bypass', onChange)}
    >Bypass</Button>
    <Button
      variant={(primaryNode?.state ?? primaryGroup?.state) === 'mute' ? 'secondary' : 'ghost'}
      size="sm"
      onclick={() =>
        ctrl.applyState(graph, (primaryNode?.state ?? primaryGroup?.state) === 'mute' ? 'normal' : 'mute', onChange)}
    >Mute</Button>
    <Button
      variant={primaryNode?.pinned === true || primaryGroup?.pinned === true ? 'secondary' : 'ghost'}
      size="sm"
      icon="pin"
      label="Pin position"
      onclick={() => ctrl.togglePin(graph, onChange)}
    />
  </div>
{/if}
