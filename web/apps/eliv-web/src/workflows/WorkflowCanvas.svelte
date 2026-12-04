<script lang="ts">
  import { Button, Popover } from 'veil-ui';
  import {
    cubicBezierPath,
    DEFAULT_NODE_WIDTH,
    portColorVar,
    resolveNodeInputs,
    resolveNodeOutputs,
    socketWorldPosition,
    type GraphEdge,
    type WorkflowCatalogSnapshot,
    type WorkflowGraph,
    type WorkflowRunStepRecord,
  } from '$core';
  import type { CanvasControl, WireDragState } from './canvas-control.svelte';
  import CanvasNodeCard from './CanvasNodeCard.svelte';

  const SWATCHES: readonly (string | null)[] = [
    null,
    '#6366f1',
    '#2563eb',
    '#0d9488',
    '#16a34a',
    '#d97706',
    '#ea580c',
    '#dc2626',
    '#db2777',
    '#7c3aed',
  ];

  let {
    graph,
    catalog,
    ctrl,
    readOnly = false,
    stepByNodeId = new Map<string, WorkflowRunStepRecord>(),
    onChange,
    onOpenInfo,
    onEnterSubgraph,
    onDropEmptyWire,
  }: {
    graph: WorkflowGraph;
    catalog: WorkflowCatalogSnapshot | null;
    ctrl: CanvasControl;
    readOnly?: boolean;
    stepByNodeId?: ReadonlyMap<string, WorkflowRunStepRecord>;
    onChange?: (next: WorkflowGraph) => void;
    onOpenInfo?: () => void;
    onEnterSubgraph?: (nodeId: string) => void;
    onDropEmptyWire?: (drag: WireDragState) => void;
  } = $props();

  let hostEl = $state<HTMLDivElement | null>(null);

  function emitChange(next: WorkflowGraph): void {
    if (!readOnly) onChange?.(next);
  }

  function edgeGeometry(edge: GraphEdge): { readonly path: string; readonly color: string; readonly chosen: boolean; readonly dimmed: boolean } | null {
    const src = graph.nodes.find((n) => n.id === edge.from);
    const dst = graph.nodes.find((n) => n.id === edge.to);
    if (src === undefined || dst === undefined) return null;
    const srcOuts = resolveNodeOutputs(src, catalog);
    const dstIns = resolveNodeInputs(dst, catalog);
    const outIdx = Math.max(0, srcOuts.findIndex((p) => p.id === edge.from_port));
    const inIdx = Math.max(0, dstIns.findIndex((p) => p.id === edge.to_port));
    const fromPt = socketWorldPosition(src, 'output', outIdx, src.ui.width ?? DEFAULT_NODE_WIDTH);
    const toPt = socketWorldPosition(dst, 'input', inIdx, dst.ui.width ?? DEFAULT_NODE_WIDTH);
    const typeId = srcOuts[outIdx]?.type_id ?? (edge.kind === 'flow' ? 'flow' : 'json');
    const srcStep = stepByNodeId.get(src.id);
    const chosen = srcStep !== undefined && srcStep.selected_ports.includes(edge.from_port);
    const dimmed = readOnly && srcStep !== undefined && edge.kind === 'flow' && !chosen;
    return { path: cubicBezierPath(fromPt, toPt), color: portColorVar(typeId), chosen, dimmed };
  }

  function onStagePointerDown(event: PointerEvent): void {
    if (hostEl === null) return;
    if (event.button === 1 || (event.button === 0 && event.altKey)) {
      ctrl.startPan(event);
    } else if (event.button === 0) {
      if (event.shiftKey && !readOnly) {
        ctrl.startMarquee(event, hostEl.getBoundingClientRect());
      } else {
        ctrl.clearSelection();
        ctrl.startPan(event);
      }
    }
  }

  function onStagePointerMove(event: PointerEvent): void {
    if (hostEl === null) return;
    ctrl.onPointerMove(event, hostEl.getBoundingClientRect(), graph, emitChange);
  }

  function onStagePointerUp(): void {
    ctrl.onPointerUp(graph, catalog, readOnly ? undefined : onDropEmptyWire);
  }

  function onStageKeyDown(event: KeyboardEvent): void {
    if (readOnly || event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement) return;
    const mod = event.ctrlKey || event.metaKey;
    const k = event.key.toLowerCase();
    if (event.key === 'Delete' || event.key === 'Backspace') {
      event.preventDefault();
      ctrl.deleteSelection(graph, emitChange);
    } else if (mod && k === 'z' && !event.shiftKey) {
      event.preventDefault();
      ctrl.undo(graph, emitChange);
    } else if ((mod && k === 'y') || (mod && event.shiftKey && k === 'z')) {
      event.preventDefault();
      ctrl.redo(graph, emitChange);
    } else if (mod && k === 'c') {
      ctrl.copySelection(graph);
    } else if (mod && k === 'v') {
      ctrl.pasteSelection(graph, emitChange);
    } else if (event.key === 'F2' && ctrl.primaryNodeId !== null) {
      ctrl.renamingNodeId = ctrl.primaryNodeId;
    } else if (mod && k === 'g') {
      event.preventDefault();
      ctrl.groupSelection(graph, emitChange);
    }
  }

  const primaryNode = $derived(
    ctrl.primaryNodeId === null ? null : (graph.nodes.find((n) => n.id === ctrl.primaryNodeId) ?? null),
  );
  const minimapBounds = $derived.by(() => {
    if (graph.nodes.length === 0) return { minX: 0, minY: 0, spanX: 1200, spanY: 700 };
    let minX = Number.POSITIVE_INFINITY;
    let minY = Number.POSITIVE_INFINITY;
    let maxX = Number.NEGATIVE_INFINITY;
    let maxY = Number.NEGATIVE_INFINITY;
    for (const n of graph.nodes) {
      minX = Math.min(minX, n.ui.x);
      minY = Math.min(minY, n.ui.y);
      maxX = Math.max(maxX, n.ui.x + 260);
      maxY = Math.max(maxY, n.ui.y + 150);
    }
    return { minX, minY, spanX: Math.max(400, maxX - minX), spanY: Math.max(300, maxY - minY) };
  });
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  bind:this={hostEl}
  class="eliv-wf-canvas-host"
  tabindex="0"
  role="application"
  aria-label={readOnly ? 'Workflow run graph' : 'Workflow studio canvas'}
  data-wiring={ctrl.wireDrag !== null ? '' : undefined}
  onpointerdown={onStagePointerDown}
  onpointermove={onStagePointerMove}
  onpointerup={onStagePointerUp}
  onwheel={(e) => {
    if (hostEl !== null) ctrl.onWheel(e, hostEl.getBoundingClientRect());
  }}
  onkeydown={onStageKeyDown}
>
  {#if !readOnly && ctrl.hasSelection}
    <div class="eliv-wf-float-bar" role="toolbar" aria-label="Selection actions" tabindex="-1" onpointerdown={(e) => e.stopPropagation()}>
      <Button variant="ghost" size="sm" icon="trash" label="Delete selection" onclick={() => ctrl.deleteSelection(graph, emitChange)} />
      <div class="eliv-wf-float-sep"></div>
      <Button variant="ghost" size="sm" icon="info" label="Inspect selection" onclick={() => onOpenInfo?.()} />
      <Popover label="Node color" icon="tag" words={false} variant="ghost" size="sm">
        {#snippet children(close)}
          <div class="eliv-wf-color-grid">
            {#each SWATCHES as color (color ?? 'none')}
              <button
                type="button"
                class="eliv-wf-swatch"
                style:background={color ?? 'var(--vl-bg-3)'}
                aria-label={color ?? 'Reset color'}
                onclick={() => {
                  ctrl.applyColor(graph, color, emitChange);
                  close();
                }}
              ></button>
            {/each}
          </div>
        {/snippet}
      </Popover>
      {#if ctrl.selectedNodes.size >= 2}
        <Button variant="ghost" size="sm" icon="box" onclick={() => ctrl.packSubgraph(graph, catalog, emitChange)}>Subgraph</Button>
        <Button variant="ghost" size="sm" icon="layers" onclick={() => ctrl.groupSelection(graph, emitChange)}>Group</Button>
      {:else if primaryNode?.kind === 'workflow.subgraph'}
        <Button variant="ghost" size="sm" icon="external" onclick={() => onEnterSubgraph?.(primaryNode.id)}>Enter</Button>
        <Button variant="ghost" size="sm" icon="fold" onclick={() => ctrl.unpackSelectedSubgraph(graph, emitChange)}>Unpack</Button>
      {/if}
      <div class="eliv-wf-float-sep"></div>
      <Button variant="ghost" size="sm" onclick={() => ctrl.applyState(graph, primaryNode?.state === 'bypass' ? 'normal' : 'bypass', emitChange)}>Bypass</Button>
      <Button variant="ghost" size="sm" onclick={() => ctrl.applyState(graph, primaryNode?.state === 'mute' ? 'normal' : 'mute', emitChange)}>Mute</Button>
      <Button variant="ghost" size="sm" icon="pin" label="Toggle pin" onclick={() => ctrl.togglePin(graph, emitChange)} />
    </div>
  {/if}

  <div
    class="eliv-wf-world"
    style:transform={`translate(${String(ctrl.viewport.panX)}px, ${String(ctrl.viewport.panY)}px) scale(${String(ctrl.viewport.zoom)})`}
  >
    {#each graph.groups as group (group.id)}
      <div
        class="eliv-wf-group"
        style:left={`${String(group.x)}px`}
        style:top={`${String(group.y)}px`}
        style:width={`${String(group.width)}px`}
        style:height={`${String(group.height)}px`}
        style:border-color={group.color ?? undefined}
        data-selected={ctrl.selectedGroups.has(group.id) ? '' : undefined}
        data-state={group.state}
      >
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="eliv-wf-group-head"
          onpointerdown={(e) => {
            e.stopPropagation();
            if (hostEl !== null) ctrl.startGroupDrag(e, hostEl.getBoundingClientRect(), graph, group.id, readOnly);
          }}
        >
          <span>{group.title}</span>
          {#if group.state !== 'normal'}<span>{group.state}</span>{/if}
        </div>
      </div>
    {/each}

    <svg class="eliv-wf-edges">
      {#each graph.edges as edge (edge.id)}
        {@const geom = edgeGeometry(edge)}
        {#if geom !== null}
          <path d={geom.path} fill="none" stroke="var(--vl-bg)" stroke-width="6" opacity={geom.dimmed ? 0.2 : 0.85} />
          <path
            class="eliv-wf-edge-hit"
            role="button"
            tabindex="-1"
            aria-label={`Select edge ${edge.from} to ${edge.to}`}
            d={geom.path}
            fill="none"
            stroke={ctrl.selectedEdges.has(edge.id) ? 'var(--vl-accent)' : geom.color}
            stroke-width={geom.chosen || ctrl.selectedEdges.has(edge.id) ? 3.2 : 2}
            stroke-dasharray={edge.kind === 'tool' || edge.kind === 'skill' ? '5 4' : undefined}
            opacity={geom.dimmed ? 0.22 : 1}
            onclick={(e) => {
              e.stopPropagation();
              ctrl.selectEdge(edge.id);
            }}
            onkeydown={(e) => {
              if (e.key === 'Enter' || e.key === ' ') ctrl.selectEdge(edge.id);
            }}
          />
        {/if}
      {/each}
      {#if ctrl.wireDrag !== null}
        <path
          d={cubicBezierPath(ctrl.wireDrag.startWorld, ctrl.wireDrag.cursorWorld)}
          fill="none"
          stroke={portColorVar(ctrl.wireDrag.typeId)}
          stroke-width="2.5"
          stroke-dasharray="4 3"
        />
      {/if}
    </svg>

    {#each graph.nodes as node (node.id)}
      <CanvasNodeCard
        {node}
        {catalog}
        edges={graph.edges}
        selected={ctrl.selectedNodes.has(node.id)}
        {readOnly}
        renaming={ctrl.renamingNodeId === node.id}
        stepRecord={stepByNodeId.get(node.id) ?? null}
        onPointerDownHead={(e) => {
          e.stopPropagation();
          if (readOnly) {
            ctrl.selectSingleNode(node.id, false);
          } else if (hostEl !== null) {
            ctrl.startNodeDrag(e, hostEl.getBoundingClientRect(), graph, node.id, false);
          }
        }}
        onToggleCollapse={() => {
          emitChange({
            ...graph,
            nodes: graph.nodes.map((n) => (n.id === node.id ? { ...n, collapsed: !n.collapsed } : n)),
          });
        }}
        onStartRename={() => {
          ctrl.renamingNodeId = node.id;
        }}
        onCommitRename={(label) => {
          const clean = label.trim() || node.label;
          ctrl.renamingNodeId = null;
          if (clean !== node.label) {
            ctrl.history.push(graph);
            emitChange({
              ...graph,
              nodes: graph.nodes.map((n) => (n.id === node.id ? { ...n, label: clean } : n)),
            });
          }
        }}
        onStartWire={(side, portId, typeId, pos) => ctrl.startWireDrag(side, node.id, portId, typeId, pos)}
        onDropWire={(side, portId) => ctrl.completeWireDrop(side, node.id, portId, graph, catalog, emitChange)}
        onEnterSubgraph={() => onEnterSubgraph?.(node.id)}
      />
    {/each}

    {#if ctrl.marquee !== null}
      <div
        class="eliv-wf-marquee"
        style:left={`${String(ctrl.marquee.x)}px`}
        style:top={`${String(ctrl.marquee.y)}px`}
        style:width={`${String(ctrl.marquee.width)}px`}
        style:height={`${String(ctrl.marquee.height)}px`}
      ></div>
    {/if}
  </div>

  <div class="eliv-wf-minimap" aria-hidden="true">
    <svg width="156" height="98" viewBox="0 0 156 98">
      {#each graph.nodes as n (n.id)}
        {@const x = ((n.ui.x - minimapBounds.minX) / minimapBounds.spanX) * 140 + 8}
        {@const y = ((n.ui.y - minimapBounds.minY) / minimapBounds.spanY) * 82 + 8}
        <rect
          {x}
          {y}
          width="14"
          height="8"
          rx="2"
          fill={ctrl.selectedNodes.has(n.id) ? 'var(--vl-accent)' : 'var(--vl-ink-3)'}
        />
      {/each}
    </svg>
  </div>

  <div class="eliv-wf-canvas-pill" role="toolbar" aria-label="Canvas zoom controls" tabindex="-1" onpointerdown={(e) => e.stopPropagation()}>
    <Button variant="ghost" size="sm" icon="minus" label="Zoom out" onclick={() => hostEl && ctrl.zoomStep(1 / 1.15, hostEl.clientWidth, hostEl.clientHeight)} />
    <span>{Math.round(ctrl.viewport.zoom * 100)}%</span>
    <Button variant="ghost" size="sm" icon="plus" label="Zoom in" onclick={() => hostEl && ctrl.zoomStep(1.15, hostEl.clientWidth, hostEl.clientHeight)} />
    <Button variant="ghost" size="sm" onclick={() => hostEl && ctrl.fitToStage(graph, hostEl.clientWidth, hostEl.clientHeight)}>Fit</Button>
    {#if !readOnly}
      <Button variant={ctrl.snapToGrid ? 'secondary' : 'ghost'} size="sm" onclick={() => (ctrl.snapToGrid = !ctrl.snapToGrid)}>Grid</Button>
    {/if}
  </div>
</div>
