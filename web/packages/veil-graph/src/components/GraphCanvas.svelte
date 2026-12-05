<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Button } from 'veil-ui';
  import { screenToWorld } from '../core/geometry';
  import type { GraphCanvasControl, GraphInteractionCallbacks } from '../core/canvas-control.svelte';
  import {
    attachCanvasObservers,
    captureHostPointer,
    handleStageDoubleClick,
    handleStageKeyDown,
    handleStagePointerDown,
    releaseHostPointer,
    scheduleAutoFit,
    structureSignature,
    type StageActions,
  } from '../core/canvas-stage';
  import type { GraphDocument, GraphNodeModel, GraphNodeState, GraphPoint, GraphTone } from '../core/types';
  import GraphEdgeLayer from './GraphEdgeLayer.svelte';
  import GraphGroup from './GraphGroup.svelte';
  import GraphHud from './GraphHud.svelte';
  import GraphNode from './GraphNode.svelte';
  import GraphSelectionBar from './GraphSelectionBar.svelte';
  import './graph-canvas.css';

  let {
    doc,
    ctrl,
    readonly = false,
    autoFitKey = '',
    interactions = {},
    onToggleCollapse,
    onCommitRename,
    onSetTone,
    onSetState,
    onTogglePin,
    onDeleteSelection,
    onDisconnectEdge,
    onUndo,
    onRedo,
    onDuplicate,
    onDoubleClickEmpty,
    onContextMenuStage,
    onContextMenuNode,
    onContextMenuGroup,
    onContextMenuEdge,
    nodeBody,
    nodeFooter,
    selectionExtra,
    overlay,
  }: {
    doc: GraphDocument;
    ctrl: GraphCanvasControl;
    readonly?: boolean;
    autoFitKey?: string;
    interactions?: GraphInteractionCallbacks;
    onToggleCollapse?: ((nodeId: string) => void) | undefined;
    onCommitRename?: ((nodeId: string, title: string) => void) | undefined;
    onSetTone?: ((tone: GraphTone) => void) | undefined;
    onSetState?: ((state: GraphNodeState) => void) | undefined;
    onTogglePin?: (() => void) | undefined;
    onDeleteSelection?: (() => void) | undefined;
    onDisconnectEdge?: ((edgeId: string) => void) | undefined;
    onUndo?: (() => void) | undefined;
    onRedo?: (() => void) | undefined;
    onDuplicate?: (() => void) | undefined;
    onDoubleClickEmpty?: ((worldPos: GraphPoint, screenPos: GraphPoint) => void) | undefined;
    onContextMenuStage?: ((worldPos: GraphPoint, event: MouseEvent) => void) | undefined;
    onContextMenuNode?: ((nodeId: string, event: MouseEvent) => void) | undefined;
    onContextMenuGroup?: ((groupId: string, event: MouseEvent) => void) | undefined;
    onContextMenuEdge?: ((edgeId: string, event: MouseEvent) => void) | undefined;
    nodeBody?: Snippet<[GraphNodeModel]>;
    nodeFooter?: Snippet<[GraphNodeModel]>;
    selectionExtra?: Snippet;
    overlay?: Snippet;
  } = $props();

  let hostEl = $state<HTMLDivElement | null>(null);
  let lastFitKey = $state('');

  const sig = $derived(structureSignature(doc));
  const renderedEdges = $derived(ctrl.renderedEdges(doc));
  const selectedEdge = $derived(renderedEdges.find((e) => e.selected) ?? null);
  const gridMinor = $derived(Math.max(8, 20 * ctrl.viewport.zoom));
  const stageActions: StageActions = {
    doc: () => doc,
    readonly: () => readonly,
    onDeleteSelection: () => onDeleteSelection?.(),
    onUndo: () => onUndo?.(),
    onRedo: () => onRedo?.(),
    onDuplicate: () => onDuplicate?.(),
    onDoubleClickEmpty: (w, s) => onDoubleClickEmpty?.(w, s),
  };

  $effect(() => (hostEl === null ? undefined : attachCanvasObservers(hostEl, ctrl)));
  $effect(() => {
    void sig;
    const raf = requestAnimationFrame(() => ctrl.measureLayout(hostEl));
    return () => cancelAnimationFrame(raf);
  });
  $effect(() => {
    if (autoFitKey === lastFitKey) return;
    return scheduleAutoFit(hostEl, doc, ctrl, () => {
      lastFitKey = autoFitKey;
    });
  });
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  bind:this={hostEl}
  class="vl-g-stage"
  tabindex="0"
  role="application"
  aria-label={readonly ? 'Read-only graph' : 'Interactive graph'}
  style:--vl-g-grid-minor={`${String(gridMinor)}px`}
  style:--vl-g-grid-major={`${String(gridMinor * 5)}px`}
  style:--vl-g-pan-x={`${String(ctrl.viewport.panX)}px`}
  style:--vl-g-pan-y={`${String(ctrl.viewport.panY)}px`}
  data-tool={ctrl.spacePanHeld ? 'pan' : 'select'}
  data-panning={ctrl.isPanning ? '' : undefined}
  data-wiring={ctrl.wireDraft !== null ? '' : undefined}
  data-wires-dim={!ctrl.showWires ? '' : undefined}
  oncontextmenu={(event) => {
    if (hostEl === null || onContextMenuStage === undefined) return;
    const target = event.target as HTMLElement | null;
    if (target?.closest('input, select, textarea, .vl-g-selbar, .vl-g-hud') !== null) return;
    const rect = hostEl.getBoundingClientRect();
    onContextMenuStage(screenToWorld({ x: event.clientX - rect.left, y: event.clientY - rect.top }, ctrl.viewport), event);
  }}
  onpointerdown={(event) => handleStagePointerDown(event, hostEl, ctrl, readonly)}
  onpointermove={(event) => hostEl && ctrl.onPointerMove(event, hostEl.getBoundingClientRect(), doc, interactions)}
  onpointerup={(event) => {
    releaseHostPointer(hostEl, event.pointerId);
    ctrl.onPointerUp(event, doc, interactions);
  }}
  onpointercancel={(event) => {
    releaseHostPointer(hostEl, event.pointerId);
    ctrl.cancelInteractions();
  }}
  ondblclick={(event) => handleStageDoubleClick(event, hostEl, ctrl, stageActions)}
  onkeydown={(event) => handleStageKeyDown(event, ctrl, stageActions)}
  onkeyup={(event) => {
    if (event.code === 'Space') ctrl.spacePanHeld = false;
  }}
>
  <GraphHud {doc} {ctrl} {readonly} />

  {#if !readonly}
    <GraphSelectionBar
      {doc}
      {ctrl}
      {onSetTone}
      {onSetState}
      {onTogglePin}
      onDelete={onDeleteSelection}
      extra={selectionExtra}
    />
  {/if}

  {#if overlay !== undefined}{@render overlay()}{/if}

  <div
    class="vl-g-world"
    style:transform={`translate(${String(ctrl.viewport.panX)}px, ${String(ctrl.viewport.panY)}px) scale(${String(ctrl.viewport.zoom)})`}
  >
    {#each doc.groups as group (group.id)}
      <GraphGroup
        {group}
        selected={ctrl.selectedGroups.has(group.id)}
        {readonly}
        onPointerDownHead={(event) => {
          event.stopPropagation();
          if (event.button === 1 || ctrl.spacePanHeld) {
            captureHostPointer(hostEl, event.pointerId);
            ctrl.startPan(event);
          } else if (event.button === 0 && hostEl !== null) {
            captureHostPointer(hostEl, event.pointerId);
            ctrl.startGroupDrag(event, hostEl.getBoundingClientRect(), doc, group.id, readonly);
          }
        }}
        onContextMenu={(event) => {
          ctrl.selectGroup(group.id);
          onContextMenuGroup?.(group.id, event);
        }}
        onStartResize={(event) => {
          if (hostEl !== null) {
            captureHostPointer(hostEl, event.pointerId);
            ctrl.startResize(event, hostEl.getBoundingClientRect(), 'group', group.id, group.width, group.height);
          }
        }}
      />
    {/each}

    <GraphEdgeLayer
      edges={renderedEdges}
      wireDraft={ctrl.wireDraft}
      {readonly}
      onHoverEdge={(id) => (ctrl.hoveredEdgeId = id)}
      onSelectEdge={(id) => ctrl.selectEdge(id)}
      onContextMenuEdge={(id, event) => {
        ctrl.selectEdge(id);
        onContextMenuEdge?.(id, event);
      }}
    />

    {#each doc.nodes as node (node.id)}
      <GraphNode
        {node}
        edges={doc.edges}
        selected={ctrl.selectedNodes.has(node.id)}
        {readonly}
        renaming={ctrl.renamingNodeId === node.id}
        wireDraft={ctrl.wireDraft}
        canConnect={interactions.canConnect}
        onPointerDownNode={(event) => {
          event.stopPropagation();
          if (event.button === 1 || ctrl.spacePanHeld) {
            captureHostPointer(hostEl, event.pointerId);
            ctrl.startPan(event);
          } else if (event.button === 0) {
            if (readonly) ctrl.selectNode(node.id, false);
            else if (hostEl !== null) {
              captureHostPointer(hostEl, event.pointerId);
              ctrl.startNodeDrag(event, hostEl.getBoundingClientRect(), doc, node.id, false);
            }
          }
        }}
        onContextMenu={(event) => {
          if (!ctrl.selectedNodes.has(node.id)) ctrl.selectNode(node.id, false);
          onContextMenuNode?.(node.id, event);
        }}
        onStartResize={(event, w, h) => {
          if (hostEl !== null) {
            captureHostPointer(hostEl, event.pointerId);
            ctrl.startResize(event, hostEl.getBoundingClientRect(), 'node', node.id, w, h);
          }
        }}
        onToggleCollapse={() => onToggleCollapse?.(node.id)}
        onStartRename={() => (ctrl.renamingNodeId = node.id)}
        onCommitRename={(title) => {
          ctrl.renamingNodeId = null;
          onCommitRename?.(node.id, title);
        }}
        onStartWire={(port, event) => {
          if (hostEl === null) return;
          captureHostPointer(hostEl, event.pointerId);
          const rect = hostEl.getBoundingClientRect();
          const btnRect = (event.currentTarget as HTMLElement).getBoundingClientRect();
          ctrl.startWireDrag(
            node.id,
            port,
            screenToWorld({ x: btnRect.left + btnRect.width / 2 - rect.left, y: btnRect.top + btnRect.height / 2 - rect.top }, ctrl.viewport),
          );
        }}
        onHoverSocket={(el, port) => ctrl.setHoveredSocket(el, hostEl, port)}
        body={nodeBody}
        footer={nodeFooter}
      />
    {/each}

    {#if ctrl.marquee !== null}
      <div
        class="vl-g-marquee"
        style:--vl-g-mx={`${String(ctrl.marquee.x)}px`}
        style:--vl-g-my={`${String(ctrl.marquee.y)}px`}
        style:--vl-g-mw={`${String(ctrl.marquee.width)}px`}
        style:--vl-g-mh={`${String(ctrl.marquee.height)}px`}
      ></div>
    {/if}
  </div>

  {#if !readonly && selectedEdge !== null && onDisconnectEdge !== undefined}
    <div
      class="vl-g-edge-del"
      role="presentation"
      style:--vl-g-del-x={`${String(ctrl.viewport.panX + selectedEdge.mid.x * ctrl.viewport.zoom)}px`}
      style:--vl-g-del-y={`${String(ctrl.viewport.panY + selectedEdge.mid.y * ctrl.viewport.zoom)}px`}
      onpointerdown={(event) => event.stopPropagation()}
    >
      <Button variant="danger" size="sm" icon="x" label="Disconnect wire" onclick={() => onDisconnectEdge(selectedEdge.edge.id)} />
    </div>
  {/if}

  {#if ctrl.hoveredSocket !== null}
    <div
      class="vl-g-tip"
      data-side={ctrl.hoveredSocket.side}
      style:--vl-g-tip-x={`${String(ctrl.hoveredSocket.screenX)}px`}
      style:--vl-g-tip-y={`${String(ctrl.hoveredSocket.screenY)}px`}
    >
      <span>{ctrl.hoveredSocket.label}</span>
      <span class="vl-g-tip-type">{ctrl.hoveredSocket.typeLabel}</span>
    </div>
  {/if}
</div>
