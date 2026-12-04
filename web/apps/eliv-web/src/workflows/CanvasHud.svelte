<script lang="ts">
  import { Icon } from 'veil-ui';
  import { DEFAULT_NODE_WIDTH, type WorkflowGraph } from '$core';
  import type { CanvasControl } from './canvas-control.svelte';

  let {
    graph,
    ctrl,
    readOnly,
    stageWidth,
    stageHeight,
    rootName,
    onFit,
    onJumpBreadcrumb,
  }: {
    graph: WorkflowGraph;
    ctrl: CanvasControl;
    readOnly: boolean;
    stageWidth: number;
    stageHeight: number;
    rootName: string;
    onFit?: (() => void) | undefined;
    onJumpBreadcrumb?: ((depth: number) => void) | undefined;
  } = $props();

  const bounds = $derived.by(() => {
    let minX = Number.POSITIVE_INFINITY;
    let minY = Number.POSITIVE_INFINITY;
    let maxX = Number.NEGATIVE_INFINITY;
    let maxY = Number.NEGATIVE_INFINITY;
    for (const n of graph.nodes) {
      minX = Math.min(minX, n.ui.x);
      minY = Math.min(minY, n.ui.y);
      maxX = Math.max(maxX, n.ui.x + (n.ui.width ?? DEFAULT_NODE_WIDTH));
      maxY = Math.max(maxY, n.ui.y + 180);
    }
    for (const g of graph.groups) {
      minX = Math.min(minX, g.x);
      minY = Math.min(minY, g.y);
      maxX = Math.max(maxX, g.x + g.width);
      maxY = Math.max(maxY, g.y + g.height);
    }
    if (!Number.isFinite(minX)) return { minX: 0, minY: 0, spanX: 1200, spanY: 700 };
    const pad = 60;
    return {
      minX: minX - pad,
      minY: minY - pad,
      spanX: Math.max(480, maxX - minX + pad * 2),
      spanY: Math.max(300, maxY - minY + pad * 2),
    };
  });

  const viewRect = $derived.by(() => {
    const worldX = -ctrl.viewport.panX / ctrl.viewport.zoom;
    const worldY = -ctrl.viewport.panY / ctrl.viewport.zoom;
    const worldW = stageWidth / ctrl.viewport.zoom;
    const worldH = stageHeight / ctrl.viewport.zoom;
    return {
      x: ((worldX - bounds.minX) / bounds.spanX) * 196,
      y: ((worldY - bounds.minY) / bounds.spanY) * 112,
      w: Math.max(12, (worldW / bounds.spanX) * 196),
      h: Math.max(8, (worldH / bounds.spanY) * 112),
    };
  });

  function onMinimapPointer(event: PointerEvent): void {
    event.stopPropagation();
    const el = event.currentTarget as SVGSVGElement;
    const rect = el.getBoundingClientRect();
    const rx = (event.clientX - rect.left) / rect.width;
    const ry = (event.clientY - rect.top) / rect.height;
    ctrl.panToWorldCenter(
      { x: bounds.minX + rx * bounds.spanX, y: bounds.minY + ry * bounds.spanY },
      stageWidth,
      stageHeight,
    );
  }
</script>

<nav class="eliv-wf-crumb" aria-label="Graph hierarchy" onpointerdown={(e) => e.stopPropagation()}>
  <button
    type="button"
    class="eliv-wf-crumb-btn"
    data-current={ctrl.subgraphStack.length === 0 ? '' : undefined}
    onclick={() => onJumpBreadcrumb?.(0)}
  >
    <Icon name="layers" />
    <span>{rootName}</span>
  </button>
  {#each ctrl.subgraphStack as subId, i (subId)}
    <span>›</span>
    <button
      type="button"
      class="eliv-wf-crumb-btn"
      data-current={i === ctrl.subgraphStack.length - 1 ? '' : undefined}
      onclick={() => onJumpBreadcrumb?.(i + 1)}
    >
      <span>{i === ctrl.subgraphStack.length - 1 ? graph.name : subId}</span>
    </button>
  {/each}
</nav>

{#if !readOnly}
  <div class="eliv-wf-hud-bl" aria-hidden="true">
    <span><span class="eliv-wf-kbd">Drag port → blank</span> add &amp; wire</span>
    <span>·</span>
    <span><span class="eliv-wf-kbd">Dbl-click</span> add</span>
    <span>·</span>
    <span><span class="eliv-wf-kbd">Shift+drag</span> box select</span>
    <span>·</span>
    <span><span class="eliv-wf-kbd">Ctrl+B</span> bypass</span>
  </div>
{/if}

<div class="eliv-wf-hud-br">
  {#if ctrl.showMinimap}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div class="eliv-wf-minimap-card" role="region" aria-label="Graph minimap" onpointerdown={(e) => e.stopPropagation()}>
      <div class="eliv-wf-minimap-head">
        <span>Minimap</span>
        <button
          type="button"
          class="eliv-wf-node-collapse"
          aria-label="Hide minimap"
          onclick={() => (ctrl.showMinimap = false)}
        >
          <Icon name="x" />
        </button>
      </div>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <svg
        class="eliv-wf-minimap-svg"
        viewBox="0 0 196 112"
        onpointerdown={onMinimapPointer}
        onpointermove={(e) => {
          if (e.buttons === 1) onMinimapPointer(e);
        }}
      >
        {#each graph.groups as g (g.id)}
          <rect
            x={((g.x - bounds.minX) / bounds.spanX) * 196}
            y={((g.y - bounds.minY) / bounds.spanY) * 112}
            width={Math.max(10, (g.width / bounds.spanX) * 196)}
            height={Math.max(8, (g.height / bounds.spanY) * 112)}
            rx="2"
            fill="var(--vl-accent-soft)"
            stroke="var(--vl-accent-edge)"
            stroke-width="0.8"
          />
        {/each}
        {#each graph.nodes as n (n.id)}
          <rect
            x={((n.ui.x - bounds.minX) / bounds.spanX) * 196}
            y={((n.ui.y - bounds.minY) / bounds.spanY) * 112}
            width={Math.max(10, ((n.ui.width ?? DEFAULT_NODE_WIDTH) / bounds.spanX) * 196)}
            height="10"
            rx="2"
            fill={ctrl.selectedNodes.has(n.id) ? 'var(--vl-accent-fill)' : 'var(--vl-line-control)'}
          />
        {/each}
        <rect
          x={viewRect.x}
          y={viewRect.y}
          width={viewRect.w}
          height={viewRect.h}
          rx="2"
          fill="color-mix(in oklab, var(--vl-accent-edge) 12%, transparent)"
          stroke="var(--vl-accent-edge)"
          stroke-width="1"
        />
      </svg>
    </div>
  {/if}

  <div
    class="eliv-wf-canvas-pill"
    role="toolbar"
    aria-label="Canvas controls"
    tabindex="-1"
    onpointerdown={(e) => e.stopPropagation()}
  >
    {#if !readOnly}
      <button
        type="button"
        class="eliv-wf-cc-btn"
        data-active={ctrl.toolMode === 'select' ? '' : undefined}
        title="Select mode (V)"
        onclick={() => (ctrl.toolMode = 'select')}
      >Sel</button>
      <button
        type="button"
        class="eliv-wf-cc-btn"
        data-active={ctrl.toolMode === 'pan' ? '' : undefined}
        title="Pan mode (H)"
        onclick={() => (ctrl.toolMode = 'pan')}
      >Pan</button>
      <div class="eliv-wf-cc-sep"></div>
    {/if}
    <button
      type="button"
      class="eliv-wf-cc-btn"
      title="Fit graph (F)"
      onclick={() => (onFit !== undefined ? onFit() : ctrl.fitToStage(graph, stageWidth, stageHeight))}
    >Fit</button>
    <button
      type="button"
      class="eliv-wf-cc-btn"
      title="Zoom out"
      onclick={() => ctrl.zoomStep(1 / 1.15, stageWidth, stageHeight)}
    >−</button>
    <button
      type="button"
      class="eliv-wf-cc-btn"
      title="Reset zoom to 100%"
      onclick={() => ctrl.resetZoom(stageWidth, stageHeight)}
    >{Math.round(ctrl.viewport.zoom * 100)}%</button>
    <button
      type="button"
      class="eliv-wf-cc-btn"
      title="Zoom in"
      onclick={() => ctrl.zoomStep(1.15, stageWidth, stageHeight)}
    >+</button>
    <div class="eliv-wf-cc-sep"></div>
    <button
      type="button"
      class="eliv-wf-cc-btn"
      data-active={ctrl.showMinimap ? '' : undefined}
      title="Toggle minimap (M)"
      onclick={() => (ctrl.showMinimap = !ctrl.showMinimap)}
    >Map</button>
    <button
      type="button"
      class="eliv-wf-cc-btn"
      data-active={ctrl.showWires ? '' : undefined}
      title="Toggle wires"
      onclick={() => (ctrl.showWires = !ctrl.showWires)}
    >Wires</button>
    {#if !readOnly}
      <button
        type="button"
        class="eliv-wf-cc-btn"
        data-active={ctrl.snapToGrid ? '' : undefined}
        title="Snap to grid"
        onclick={() => (ctrl.snapToGrid = !ctrl.snapToGrid)}
      >Grid</button>
    {/if}
  </div>
</div>
