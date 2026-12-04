<script lang="ts">
  import { untrack } from 'svelte';
  import {
    cubicBezierMidpoint,
    cubicBezierMidpointAngle,
    cubicBezierPath,
    DEFAULT_NODE_WIDTH,
    isBranchFlowPort,
    normalizeNodeColorKey,
    portColorVar,
    portSemanticTone,
    resolveNodeInputs,
    resolveNodeOutputs,
    screenToWorld,
    snapPoint,
    socketWorldPosition,
    type CanvasPoint,
    type GraphEdge,
    type WorkflowCatalogSnapshot,
    type WorkflowGraph,
    type WorkflowRunStepRecord,
  } from '$core';
  import type { CanvasControl, MeasuredNodeSize, WireDragState } from './canvas-control.svelte';
  import { buildCanvasMenuItems, type CanvasContextTarget, type ContextMenuItem } from './canvas-context-menu';
  import CanvasHud from './CanvasHud.svelte';
  import CanvasNodeCard from './CanvasNodeCard.svelte';
  import CanvasSelectionBar from './CanvasSelectionBar.svelte';
  import StudioContextMenu from './StudioContextMenu.svelte';

  const DRAG_MIME = 'application/x-eliv-node-kind';

  let {
    graph,
    rootName = '',
    catalog,
    ctrl,
    readOnly = false,
    pendingWire = null,
    stepByNodeId = new Map<string, WorkflowRunStepRecord>(),
    onChange,
    onOpenInfo,
    onToggleInspector,
    onOpenBigEditor,
    onEnterSubgraph,
    onJumpBreadcrumb,
    onRequestAddNode,
    onDropNodeKind,
    onDropEmptyWire,
  }: {
    graph: WorkflowGraph;
    rootName?: string;
    catalog: WorkflowCatalogSnapshot | null;
    ctrl: CanvasControl;
    readOnly?: boolean;
    pendingWire?: WireDragState | null;
    stepByNodeId?: ReadonlyMap<string, WorkflowRunStepRecord>;
    onChange?: (next: WorkflowGraph) => void;
    onOpenInfo?: () => void;
    onToggleInspector?: () => void;
    onOpenBigEditor?: (nodeId: string, key: string, label: string, mono: boolean) => void;
    onEnterSubgraph?: (nodeId: string) => void;
    onJumpBreadcrumb?: (depth: number) => void;
    onRequestAddNode?: (worldPos: CanvasPoint, screenPos: CanvasPoint) => void;
    onDropNodeKind?: (kind: string, worldPos: CanvasPoint) => void;
    onDropEmptyWire?: (drag: WireDragState, screenPos: CanvasPoint) => void;
  } = $props();

  let hostEl = $state<HTMLDivElement | null>(null);
  let dragOverCanvas = $state(false);
  let dropGhostPos = $state<CanvasPoint | null>(null);
  let prevStationaryClick: { readonly x: number; readonly y: number; readonly at: number } | null = null;
  let allowNextDoubleClick = false;
  let socketOffsets = $state.raw<ReadonlyMap<string, CanvasPoint>>(new Map());
  let nodeSizes = $state.raw<ReadonlyMap<string, MeasuredNodeSize>>(new Map());
  let lastAutoFitKey = $state<string>('');
  let contextMenu = $state<{ readonly x: number; readonly y: number; readonly items: readonly ContextMenuItem[] } | null>(
    null,
  );

  function openContextMenu(event: MouseEvent, target: CanvasContextTarget): void {
    event.preventDefault();
    event.stopPropagation();
    const items = buildCanvasMenuItems({
      target,
      graph,
      catalog,
      ctrl,
      readOnly,
      onChange: emitChange,
      onFit: () => ctrl.fitToStage(graph, ctrl.stageWidth, ctrl.stageHeight, nodeSizes),
      onOpenInfo,
      onEnterSubgraph,
      onRequestAddNode,
    });
    if (items.length > 0) contextMenu = { x: event.clientX, y: event.clientY, items };
  }

  function emitChange(next: WorkflowGraph): void {
    if (!readOnly) onChange?.(next);
  }

  function capturePointer(pointerId: number): void {
    try {
      hostEl?.setPointerCapture(pointerId);
    } catch {
      // Ignore synthetic events without an active pointer.
    }
  }

  function releasePointer(pointerId: number): void {
    try {
      if (hostEl?.hasPointerCapture(pointerId) === true) hostEl.releasePointerCapture(pointerId);
    } catch {
      // Ignore already-released pointers.
    }
  }

  function measureLayout(): void {
    if (hostEl === null) return;
    const hostRect = hostEl.getBoundingClientRect();
    if (hostRect.width > 0 && hostRect.height > 0) {
      ctrl.stageWidth = hostRect.width;
      ctrl.stageHeight = hostRect.height;
    }
    const zoom = ctrl.viewport.zoom;
    const nextOffsets = new Map<string, CanvasPoint>();
    const nextSizes = new Map<string, MeasuredNodeSize>();
    const nodeEls = hostEl.querySelectorAll<HTMLElement>('[data-node-id]');
    for (const nodeEl of nodeEls) {
      const nid = nodeEl.dataset['nodeId'];
      const nodeRect = nodeEl.getBoundingClientRect();
      if (nid !== undefined) {
        nextSizes.set(nid, { width: nodeRect.width / zoom, height: nodeRect.height / zoom });
      }
      const buttons = nodeEl.querySelectorAll<HTMLElement>('[data-socket-key]');
      for (const btn of buttons) {
        const key = btn.dataset['socketKey'];
        if (key === undefined) continue;
        const r = btn.getBoundingClientRect();
        nextOffsets.set(key, {
          x: (r.left + r.width / 2 - nodeRect.left) / zoom,
          y: (r.top + r.height / 2 - nodeRect.top) / zoom,
        });
      }
    }
    socketOffsets = nextOffsets;
    nodeSizes = nextSizes;
  }

  /** Structural signature excluding node (x, y) so 120Hz node dragging causes zero DOM reflows. */
  const structureSig = $derived.by(() => {
    const nPart = graph.nodes
      .map((n) => {
        const outs = Array.isArray(n.config['outputs']) ? n.config['outputs'].length : 0;
        const branches = Array.isArray(n.config['branches']) ? n.config['branches'].length : 0;
        return `${n.id}:${n.collapsed ? '1' : '0'}:${String(n.ui.width ?? 0)}:${String(outs)}:${String(branches)}`;
      })
      .join('|');
    const ePart = graph.edges.map((e) => `${e.to}:${e.to_port}`).join('|');
    return `${nPart}||${ePart}||${String(catalog?.nodes.length ?? 0)}`;
  });

  $effect(() => {
    const el = hostEl;
    if (el === null) return;
    const onWheel = (e: WheelEvent): void => {
      ctrl.onWheel(e, el.getBoundingClientRect());
    };
    const onWindowBlur = (): void => ctrl.cancelInteractions();
    el.addEventListener('wheel', onWheel, { passive: false });
    globalThis.addEventListener('blur', onWindowBlur);
    const ro = new ResizeObserver(() => {
      ctrl.stageWidth = el.clientWidth;
      ctrl.stageHeight = el.clientHeight;
      measureLayout();
    });
    ro.observe(el);
    return () => {
      el.removeEventListener('wheel', onWheel);
      globalThis.removeEventListener('blur', onWindowBlur);
      ro.disconnect();
    };
  });

  $effect(() => {
    void structureSig;
    const raf = requestAnimationFrame(() => measureLayout());
    return () => cancelAnimationFrame(raf);
  });

  $effect(() => {
    const fitKey = `${graph.id}:${String(ctrl.subgraphStack.length)}`;
    let raf: number | null = null;
    if (hostEl !== null && graph.nodes.length > 0 && fitKey !== lastAutoFitKey) {
      lastAutoFitKey = fitKey;
      const el = hostEl;
      raf = requestAnimationFrame(() => {
        measureLayout();
        untrack(() => ctrl.fitToStage(graph, el.clientWidth, el.clientHeight, nodeSizes));
      });
    }
    return () => {
      if (raf !== null) cancelAnimationFrame(raf);
    };
  });

  function resolveSocketPos(nodeId: string, side: 'in' | 'out', portId: string): CanvasPoint | null {
    const node = graph.nodes.find((n) => n.id === nodeId);
    if (node === undefined) return null;
    if (!node.collapsed) {
      const offset = socketOffsets.get(`${nodeId}:${side}:${portId}`);
      if (offset !== undefined) return { x: node.ui.x + offset.x, y: node.ui.y + offset.y };
    }
    if (side === 'out') {
      const outs = resolveNodeOutputs(node, catalog);
      const idx = Math.max(0, outs.findIndex((p) => p.id === portId));
      return socketWorldPosition(node, 'output', idx, node.ui.width ?? DEFAULT_NODE_WIDTH);
    }
    const ins = resolveNodeInputs(node, catalog);
    const idx = Math.max(0, ins.findIndex((p) => p.id === portId));
    return socketWorldPosition(node, 'input', idx, node.ui.width ?? DEFAULT_NODE_WIDTH);
  }

  interface EdgeRenderModel {
    readonly edge: GraphEdge;
    readonly path: string;
    readonly mid: CanvasPoint;
    readonly angle: number;
    readonly color: string;
    readonly chosen: boolean;
    readonly dimmed: boolean;
    readonly connSelected: boolean;
    readonly selected: boolean;
    readonly hovered: boolean;
  }

  const renderedEdges = $derived.by((): readonly EdgeRenderModel[] => {
    const out: EdgeRenderModel[] = [];
    for (const edge of graph.edges) {
      const fromPt = resolveSocketPos(edge.from, 'out', edge.from_port);
      const toPt = resolveSocketPos(edge.to, 'in', edge.to_port);
      if (fromPt === null || toPt === null) continue;
      const src = graph.nodes.find((n) => n.id === edge.from);
      const srcOuts = src === undefined ? [] : resolveNodeOutputs(src, catalog);
      const outPort = srcOuts.find((p) => p.id === edge.from_port);
      const typeId =
        outPort?.type_id ??
        (edge.kind === 'flow' ? 'flow' : edge.kind === 'tool' ? 'tool' : edge.kind === 'skill' ? 'skill' : 'json');
      const tone = src !== undefined && isBranchFlowPort(src.kind, typeId) ? portSemanticTone(edge.from_port, typeId) : null;
      const srcStep = stepByNodeId.get(edge.from);
      const chosen = srcStep !== undefined && srcStep.selected_ports.includes(edge.from_port);
      const dimmed = readOnly && srcStep !== undefined && edge.kind === 'flow' && !chosen;
      const connSelected = ctrl.selectedNodes.has(edge.from) || ctrl.selectedNodes.has(edge.to);
      out.push({
        edge,
        path: cubicBezierPath(fromPt, toPt),
        mid: cubicBezierMidpoint(fromPt, toPt),
        angle: cubicBezierMidpointAngle(fromPt, toPt),
        color: portColorVar(typeId, tone),
        chosen,
        dimmed,
        connSelected,
        selected: ctrl.selectedEdges.has(edge.id),
        hovered: ctrl.hoveredEdgeId === edge.id,
      });
    }
    return out.toSorted((a, b) => Number(a.connSelected || a.selected) - Number(b.connSelected || b.selected));
  });

  const selectedEdgeModel = $derived(renderedEdges.find((e) => e.selected) ?? null);
  const gridMinor = $derived(Math.max(8, 20 * ctrl.viewport.zoom));
  const gridMajor = $derived(gridMinor * 5);
  const activePreviewWire = $derived(ctrl.wireDrag ?? pendingWire);
  const wireEndPoint = $derived(activePreviewWire?.snapTarget?.worldPos ?? activePreviewWire?.cursorWorld ?? null);

  function onStagePointerDown(event: PointerEvent): void {
    if (hostEl === null) return;
    contextMenu = null;
    if (event.button === 1 || (event.button === 0 && (event.altKey || ctrl.spacePanHeld))) {
      capturePointer(event.pointerId);
      ctrl.startPan(event);
    } else if (event.button === 0) {
      capturePointer(event.pointerId);
      if (event.shiftKey && !readOnly) {
        ctrl.startMarquee(event, hostEl.getBoundingClientRect());
      } else {
        ctrl.clearSelection();
        ctrl.startPan(event);
      }
    }
  }

  function onStageDoubleClick(event: MouseEvent): void {
    if (readOnly || hostEl === null || ctrl.spacePanHeld) return;
    if (!allowNextDoubleClick) return;
    allowNextDoubleClick = false;
    const target = event.target as HTMLElement | null;
    if (target?.closest('.eliv-wf-node, .eliv-wf-group, .eliv-wf-float-bar, .eliv-wf-hud-br, .eliv-wf-crumb') !== null) {
      return;
    }
    const rect = hostEl.getBoundingClientRect();
    const world = screenToWorld({ x: event.clientX - rect.left, y: event.clientY - rect.top }, ctrl.viewport);
    onRequestAddNode?.(world, { x: event.clientX, y: event.clientY });
  }

  function isEditableTarget(target: EventTarget | null): boolean {
    return target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement;
  }

  function handleEditShortcut(event: KeyboardEvent, mod: boolean, k: string): void {
    if (event.key === 'Delete' || event.key === 'Backspace') {
      event.preventDefault();
      ctrl.deleteSelection(graph, emitChange);
    } else if (mod && k === 'z' && !event.shiftKey) {
      event.preventDefault();
      ctrl.undo(graph, emitChange);
    } else if ((mod && k === 'y') || (mod && event.shiftKey && k === 'z')) {
      event.preventDefault();
      ctrl.redo(graph, emitChange);
    } else if (mod && k === 'b') {
      event.preventDefault();
      const first = graph.nodes.find((n) => ctrl.selectedNodes.has(n.id));
      ctrl.applyState(graph, first?.state === 'bypass' ? 'normal' : 'bypass', emitChange);
    } else if (mod && k === 'c') {
      ctrl.copySelection(graph);
    } else if (mod && k === 'v') {
      ctrl.pasteSelection(graph, emitChange);
    } else if (event.key === 'F2' && ctrl.primaryNodeId !== null) {
      ctrl.renamingNodeId = ctrl.primaryNodeId;
    } else if (mod && k === 'g') {
      event.preventDefault();
      ctrl.groupSelection(graph, emitChange);
    } else if (event.shiftKey && k === 'a' && hostEl !== null) {
      event.preventDefault();
      const rect = hostEl.getBoundingClientRect();
      onRequestAddNode?.(ctrl.viewportSpawnPoint(graph), { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 });
    }
  }

  function onStageKeyDown(event: KeyboardEvent): void {
    if (isEditableTarget(event.target)) return;
    if (event.code === 'Space' && !event.repeat) {
      event.preventDefault();
      ctrl.spacePanHeld = true;
      return;
    }
    const mod = event.ctrlKey || event.metaKey;
    const k = event.key.toLowerCase();
    if (k === 'f' && !mod) {
      ctrl.fitToStage(graph, ctrl.stageWidth, ctrl.stageHeight, nodeSizes);
      return;
    }
    if (k === 'm' && !mod) {
      ctrl.showMinimap = !ctrl.showMinimap;
      return;
    }
    if (k === 'i' && !mod) {
      onToggleInspector?.();
      return;
    }
    if (!readOnly) handleEditShortcut(event, mod, k);
  }

  function handleHoverSocket(el: HTMLElement | null, side: 'input' | 'output', label: string, typeId: string): void {
    if (el === null || hostEl === null || ctrl.wireDrag !== null) {
      ctrl.hoveredSocket = null;
      return;
    }
    const hostRect = hostEl.getBoundingClientRect();
    const r = el.getBoundingClientRect();
    ctrl.hoveredSocket = {
      side,
      label,
      typeId,
      screenX: side === 'input' ? r.left - hostRect.left - 10 : r.right - hostRect.left + 10,
      screenY: r.top + r.height / 2 - hostRect.top,
    };
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  bind:this={hostEl}
  class="eliv-wf-canvas-host"
  tabindex="0"
  role="application"
  aria-label={readOnly ? 'Workflow run graph' : 'Workflow studio canvas'}
  style:background-size={`${String(gridMajor)}px ${String(gridMajor)}px, ${String(gridMajor)}px ${String(gridMajor)}px, ${String(gridMinor)}px ${String(gridMinor)}px, ${String(gridMinor)}px ${String(gridMinor)}px`}
  style:background-position={`${String(ctrl.viewport.panX)}px ${String(ctrl.viewport.panY)}px`}
  data-tool={ctrl.spacePanHeld ? 'pan' : 'select'}
  data-panning={ctrl.isPanning ? '' : undefined}
  data-wiring={ctrl.wireDrag !== null ? '' : undefined}
  data-wires-hidden={!ctrl.showWires ? '' : undefined}
  data-drop-active={dragOverCanvas ? '' : undefined}
  oncontextmenu={(e) => {
    if (hostEl === null) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest('input, select, textarea, .eliv-wf-float-bar, .eliv-wf-hud-br, .eliv-wf-crumb') !== null) {
      return;
    }
    const rect = hostEl.getBoundingClientRect();
    const worldPos = screenToWorld({ x: e.clientX - rect.left, y: e.clientY - rect.top }, ctrl.viewport);
    openContextMenu(e, { kind: 'stage', worldPos, screenPos: { x: e.clientX, y: e.clientY } });
  }}
  onpointerdown={onStagePointerDown}
  onpointermove={(e) => hostEl && ctrl.onPointerMove(e, hostEl.getBoundingClientRect(), graph, socketOffsets, catalog, emitChange)}
  onpointerup={(e) => {
    releasePointer(e.pointerId);
    if (ctrl.isPanning && ctrl.lastPanMovedPx <= 5) {
      const now = Date.now();
      allowNextDoubleClick =
        prevStationaryClick !== null &&
        now - prevStationaryClick.at <= 450 &&
        Math.hypot(e.clientX - prevStationaryClick.x, e.clientY - prevStationaryClick.y) <= 10;
      prevStationaryClick = { x: e.clientX, y: e.clientY, at: now };
    } else {
      allowNextDoubleClick = false;
      prevStationaryClick = null;
    }
    ctrl.onPointerUp(
      graph,
      catalog,
      emitChange,
      readOnly
        ? undefined
        : (drag) => {
            onDropEmptyWire?.(drag, { x: e.clientX, y: e.clientY });
          },
    );
  }}
  onpointercancel={(e) => {
    releasePointer(e.pointerId);
    ctrl.cancelInteractions();
  }}
  ondragover={(e) => {
    if (readOnly || hostEl === null) return;
    if (e.dataTransfer?.types.includes(DRAG_MIME) === true) {
      e.preventDefault();
      e.dataTransfer.dropEffect = 'copy';
      dragOverCanvas = true;
      const rect = hostEl.getBoundingClientRect();
      const world = screenToWorld({ x: e.clientX - rect.left, y: e.clientY - rect.top }, ctrl.viewport);
      dropGhostPos = snapPoint({ x: world.x - DEFAULT_NODE_WIDTH / 2, y: world.y - 16 }, ctrl.snapToGrid);
    }
  }}
  ondragleave={(e) => {
    if (e.currentTarget === e.target) {
      dragOverCanvas = false;
      dropGhostPos = null;
    }
  }}
  ondrop={(e) => {
    dragOverCanvas = false;
    dropGhostPos = null;
    if (readOnly || hostEl === null) return;
    const kind = e.dataTransfer?.getData(DRAG_MIME) ?? '';
    if (kind === '') return;
    e.preventDefault();
    const rect = hostEl.getBoundingClientRect();
    const world = screenToWorld({ x: e.clientX - rect.left, y: e.clientY - rect.top }, ctrl.viewport);
    onDropNodeKind?.(kind, world);
  }}
  ondblclick={onStageDoubleClick}
  onkeydown={onStageKeyDown}
  onkeyup={(e) => {
    if (e.code === 'Space') ctrl.spacePanHeld = false;
  }}
>
  <CanvasHud
    {graph}
    {ctrl}
    {readOnly}
    stageWidth={ctrl.stageWidth}
    stageHeight={ctrl.stageHeight}
    rootName={rootName || graph.name}
    onFit={() => ctrl.fitToStage(graph, ctrl.stageWidth, ctrl.stageHeight, nodeSizes)}
    {onJumpBreadcrumb}
  />

  {#if !readOnly}
    <CanvasSelectionBar
      {graph}
      {catalog}
      {ctrl}
      stageWidth={ctrl.stageWidth}
      onChange={emitChange}
      {onOpenInfo}
      {onEnterSubgraph}
    />
  {/if}

  <div
    class="eliv-wf-world"
    style:transform={`translate(${String(ctrl.viewport.panX)}px, ${String(ctrl.viewport.panY)}px) scale(${String(ctrl.viewport.zoom)})`}
  >
    {#each graph.groups as group (group.id)}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="eliv-wf-group"
        style:left={`${String(group.x)}px`}
        style:top={`${String(group.y)}px`}
        style:width={`${String(group.width)}px`}
        style:height={`${String(group.height)}px`}
        data-color={normalizeNodeColorKey(group.color) ?? undefined}
        data-selected={ctrl.selectedGroups.has(group.id) ? '' : undefined}
        data-state={group.state}
        oncontextmenu={(e) => {
          ctrl.selectGroup(group.id);
          openContextMenu(e, { kind: 'group', groupId: group.id });
        }}
      >
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="eliv-wf-group-head"
          onpointerdown={(e) => {
            e.stopPropagation();
            if (e.button === 1 || ctrl.spacePanHeld) {
              capturePointer(e.pointerId);
              ctrl.startPan(e);
              return;
            }
            if (e.button !== 0) return;
            if (hostEl !== null) {
              capturePointer(e.pointerId);
              ctrl.startGroupDrag(e, hostEl.getBoundingClientRect(), graph, group.id, readOnly);
            }
          }}
        >
          <span class="eliv-wf-group-lead">
            <span class="eliv-wf-group-dot"></span>
            <span>{group.title}</span>
          </span>
          {#if group.state !== 'normal'}<span class="eliv-wf-state-pill">{group.state}</span>{/if}
        </div>
        {#if !readOnly}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="eliv-wf-resize"
            title="Drag to resize container"
            onpointerdown={(e) => {
              e.stopPropagation();
              if (hostEl !== null) {
                capturePointer(e.pointerId);
                ctrl.startResize(e, hostEl.getBoundingClientRect(), 'group', group.id, group.width, group.height);
              }
            }}
          >⌟</div>
        {/if}
      </div>
    {/each}

    <svg class="eliv-wf-edges">
      {#each renderedEdges as item (item.edge.id)}
        {@const stroke = item.selected
          ? 'var(--vl-accent-fill)'
          : item.connSelected && !readOnly
            ? 'var(--wf-sel-ring)'
            : item.color}
        <g>
          <path
            class="eliv-wf-edge-casing"
            data-conn-selected={item.connSelected ? '' : undefined}
            d={item.path}
            opacity={item.dimmed ? 0.14 : 0.92}
          />
          <path
            class="eliv-wf-edge-path"
            d={item.path}
            {stroke}
            stroke-width={item.edge.kind === 'flow'
              ? item.chosen || item.selected || item.hovered
                ? 3.8
                : item.connSelected
                  ? 3.3
                  : 2.8
              : item.selected || item.hovered
                ? 3
                : item.connSelected
                  ? 2.4
                  : 1.9}
            stroke-dasharray={item.edge.kind === 'tool' ? '5 4' : item.edge.kind === 'skill' ? '3 4' : undefined}
            opacity={item.dimmed ? 0.18 : 1}
          />
          {#if item.edge.kind === 'flow'}
            <polygon
              class="eliv-wf-edge-arrow"
              points="-5.5,-4.2 6,0 -5.5,4.2 -2.6,0"
              transform={`translate(${String(item.mid.x)} ${String(item.mid.y)}) rotate(${String(item.angle)})`}
              fill={stroke}
              opacity={item.dimmed ? 0.18 : 1}
            />
          {:else}
            <circle
              class="eliv-wf-edge-mid"
              cx={item.mid.x}
              cy={item.mid.y}
              r={item.hovered || item.selected ? 3.8 : 2.5}
              fill={stroke}
              opacity={item.dimmed ? 0.18 : 1}
            />
          {/if}
          <path
            class="eliv-wf-edge-hit"
            role="button"
            tabindex="-1"
            aria-label={`Select wire from ${item.edge.from} to ${item.edge.to}`}
            d={item.path}
            onpointerenter={() => (ctrl.hoveredEdgeId = item.edge.id)}
            onpointerleave={() => {
              if (ctrl.hoveredEdgeId === item.edge.id) ctrl.hoveredEdgeId = null;
            }}
            onpointerdown={(e) => {
              e.stopPropagation();
              ctrl.selectEdge(item.edge.id);
            }}
            oncontextmenu={(e) => {
              ctrl.selectEdge(item.edge.id);
              openContextMenu(e, { kind: 'edge', edgeId: item.edge.id });
            }}
          />
        </g>
      {/each}
      {#if activePreviewWire !== null && wireEndPoint !== null}
        {@const prevFrom = activePreviewWire.side === 'from_output' ? activePreviewWire.startWorld : wireEndPoint}
        {@const prevTo = activePreviewWire.side === 'from_output' ? wireEndPoint : activePreviewWire.startWorld}
        {@const prevStroke = activePreviewWire.snapTarget !== null ? 'var(--vl-ok-dot)' : portColorVar(activePreviewWire.typeId)}
        {@const prevIsFlow = activePreviewWire.typeId === 'flow'}
        {@const prevMid = cubicBezierMidpoint(prevFrom, prevTo)}
        {@const prevAngle = cubicBezierMidpointAngle(prevFrom, prevTo)}
        <path
          d={cubicBezierPath(prevFrom, prevTo)}
          fill="none"
          stroke={prevStroke}
          stroke-width={activePreviewWire.snapTarget !== null ? (prevIsFlow ? 3.6 : 3) : prevIsFlow ? 2.8 : 2.2}
          stroke-dasharray={activePreviewWire.snapTarget !== null ? undefined : prevIsFlow ? '8 5' : '6 4'}
        />
        {#if prevIsFlow}
          <polygon
            class="eliv-wf-edge-arrow"
            points="-5.5,-4.2 6,0 -5.5,4.2 -2.6,0"
            transform={`translate(${String(prevMid.x)} ${String(prevMid.y)}) rotate(${String(prevAngle)})`}
            fill={prevStroke}
          />
        {/if}
      {/if}
    </svg>

    {#each graph.nodes as node (node.id)}
      <CanvasNodeCard
        {node}
        nodes={graph.nodes}
        {catalog}
        edges={graph.edges}
        selected={ctrl.selectedNodes.has(node.id)}
        {readOnly}
        renaming={ctrl.renamingNodeId === node.id}
        wireDrag={ctrl.wireDrag}
        stepRecord={stepByNodeId.get(node.id) ?? null}
        onPointerDownNode={(e) => {
          e.stopPropagation();
          contextMenu = null;
          if (e.button === 1 || ctrl.spacePanHeld) {
            capturePointer(e.pointerId);
            ctrl.startPan(e);
            return;
          }
          if (e.button !== 0) return;
          if (readOnly) ctrl.selectSingleNode(node.id, false);
          else if (hostEl !== null) {
            capturePointer(e.pointerId);
            ctrl.startNodeDrag(e, hostEl.getBoundingClientRect(), graph, node.id, false);
          }
        }}
        onContextMenu={(e) => {
          if (!ctrl.selectedNodes.has(node.id)) ctrl.selectSingleNode(node.id, false);
          openContextMenu(e, { kind: 'node', nodeId: node.id });
        }}
        onStartResize={(e, w, h) => {
          if (hostEl !== null) {
            capturePointer(e.pointerId);
            ctrl.startResize(e, hostEl.getBoundingClientRect(), 'node', node.id, w, h);
          }
        }}
        onToggleCollapse={() => {
          emitChange({
            ...graph,
            nodes: graph.nodes.map((n) => (n.id === node.id ? { ...n, collapsed: !n.collapsed } : n)),
          });
        }}
        onStartRename={() => (ctrl.renamingNodeId = node.id)}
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
        onConfigChange={(key, value) => ctrl.updateNodeConfig(graph, node.id, key, value, emitChange)}
        onAddBranch={() => ctrl.addDynamicBranch(graph, node.id, emitChange)}
        onOpenBigEditor={(key, label, mono) => onOpenBigEditor?.(node.id, key, label, mono)}
        onOpenInspector={() => {
          ctrl.selectSingleNode(node.id, false);
          onOpenInfo?.();
        }}
        onStartWire={(side, portId, typeId, e) => {
          if (hostEl === null) return;
          capturePointer(e.pointerId);
          const rect = hostEl.getBoundingClientRect();
          const btnRect = (e.currentTarget as HTMLElement).getBoundingClientRect();
          const startWorld = screenToWorld(
            { x: btnRect.left + btnRect.width / 2 - rect.left, y: btnRect.top + btnRect.height / 2 - rect.top },
            ctrl.viewport,
          );
          ctrl.startWireDrag(side, node.id, portId, typeId, startWorld);
        }}
        onHoverSocket={handleHoverSocket}
        onEnterSubgraph={() => onEnterSubgraph?.(node.id)}
      />
    {/each}

    {#if dropGhostPos !== null}
      <div
        class="eliv-wf-drop-ghost"
        style:left={`${String(dropGhostPos.x)}px`}
        style:top={`${String(dropGhostPos.y)}px`}
      >
        Drop node here
      </div>
    {/if}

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

  {#if !readOnly && selectedEdgeModel !== null}
    <button
      type="button"
      class="eliv-wf-edge-del"
      style:left={`${String(ctrl.viewport.panX + selectedEdgeModel.mid.x * ctrl.viewport.zoom)}px`}
      style:top={`${String(ctrl.viewport.panY + selectedEdgeModel.mid.y * ctrl.viewport.zoom)}px`}
      title="Disconnect wire (Delete)"
      aria-label="Disconnect wire"
      onpointerdown={(e) => e.stopPropagation()}
      onclick={() => ctrl.disconnectEdge(graph, selectedEdgeModel.edge.id, emitChange)}
    >×</button>
  {/if}

  {#if ctrl.hoveredSocket !== null}
    <div
      class="eliv-wf-socket-tip"
      style:left={`${String(ctrl.hoveredSocket.screenX)}px`}
      style:top={`${String(ctrl.hoveredSocket.screenY)}px`}
      style:transform={ctrl.hoveredSocket.side === 'input' ? 'translate(-100%, -50%)' : 'translate(0, -50%)'}
    >
      <span>
        {ctrl.hoveredSocket.typeId === 'flow'
          ? `Run flow: ${ctrl.hoveredSocket.label}`
          : `${ctrl.hoveredSocket.side === 'input' ? 'Input' : 'Output'}: ${ctrl.hoveredSocket.label}`}
      </span>
      <span class="eliv-wf-socket-tip-type">
        {ctrl.hoveredSocket.typeId === 'flow' ? 'RUN FLOW' : ctrl.hoveredSocket.typeId.toUpperCase()}
      </span>
    </div>
  {/if}

  {#if contextMenu !== null}
    <StudioContextMenu
      x={contextMenu.x}
      y={contextMenu.y}
      items={contextMenu.items}
      onClose={() => (contextMenu = null)}
    />
  {/if}
</div>
