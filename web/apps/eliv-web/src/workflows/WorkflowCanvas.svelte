<script lang="ts">
  import { untrack } from 'svelte';
  import {
    cubicBezierMidpoint,
    cubicBezierPath,
    DEFAULT_NODE_WIDTH,
    isBranchFlowPort,
    normalizeNodeColorKey,
    portColorVar,
    portSemanticTone,
    resolveNodeInputs,
    resolveNodeOutputs,
    screenToWorld,
    socketWorldPosition,
    type CanvasPoint,
    type GraphEdge,
    type WorkflowCatalogSnapshot,
    type WorkflowGraph,
    type WorkflowRunStepRecord,
  } from '$core';
  import type { CanvasControl, WireDragState } from './canvas-control.svelte';
  import CanvasHud from './CanvasHud.svelte';
  import CanvasNodeCard from './CanvasNodeCard.svelte';
  import CanvasSelectionBar from './CanvasSelectionBar.svelte';

  let {
    graph,
    rootName = '',
    catalog,
    ctrl,
    readOnly = false,
    stepByNodeId = new Map<string, WorkflowRunStepRecord>(),
    onChange,
    onOpenInfo,
    onOpenBigEditor,
    onEnterSubgraph,
    onJumpBreadcrumb,
    onRequestAddNode,
    onDropEmptyWire,
  }: {
    graph: WorkflowGraph;
    rootName?: string;
    catalog: WorkflowCatalogSnapshot | null;
    ctrl: CanvasControl;
    readOnly?: boolean;
    stepByNodeId?: ReadonlyMap<string, WorkflowRunStepRecord>;
    onChange?: (next: WorkflowGraph) => void;
    onOpenInfo?: () => void;
    onOpenBigEditor?: (nodeId: string, key: string, label: string, mono: boolean) => void;
    onEnterSubgraph?: (nodeId: string) => void;
    onJumpBreadcrumb?: (depth: number) => void;
    onRequestAddNode?: (worldPos: CanvasPoint) => void;
    onDropEmptyWire?: (drag: WireDragState) => void;
  } = $props();

  let hostEl = $state<HTMLDivElement | null>(null);
  let stageWidth = $state(960);
  let stageHeight = $state(600);
  let socketOffsets = $state.raw<ReadonlyMap<string, CanvasPoint>>(new Map());
  let lastAutoFitKey = $state<string>('');

  function emitChange(next: WorkflowGraph): void {
    if (!readOnly) onChange?.(next);
  }

  function measureSockets(): void {
    if (hostEl === null) return;
    const hostRect = hostEl.getBoundingClientRect();
    if (hostRect.width > 0 && hostRect.height > 0) {
      stageWidth = hostRect.width;
      stageHeight = hostRect.height;
    }
    const zoom = ctrl.viewport.zoom;
    const next = new Map<string, CanvasPoint>();
    const nodeEls = hostEl.querySelectorAll<HTMLElement>('[data-node-id]');
    for (const nodeEl of nodeEls) {
      const nodeRect = nodeEl.getBoundingClientRect();
      const buttons = nodeEl.querySelectorAll<HTMLElement>('[data-socket-key]');
      for (const btn of buttons) {
        const key = btn.dataset['socketKey'];
        if (key === undefined) continue;
        const r = btn.getBoundingClientRect();
        next.set(key, {
          x: (r.left + r.width / 2 - nodeRect.left) / zoom,
          y: (r.top + r.height / 2 - nodeRect.top) / zoom,
        });
      }
    }
    socketOffsets = next;
  }

  $effect(() => {
    const el = hostEl;
    if (el === null) return;
    const ro = new ResizeObserver(() => {
      stageWidth = el.clientWidth;
      stageHeight = el.clientHeight;
      measureSockets();
    });
    ro.observe(el);
    return () => ro.disconnect();
  });

  $effect(() => {
    const key = `${graph.id}:${String(ctrl.subgraphStack.length)}:${String(graph.nodes.length)}`;
    if (hostEl !== null && graph.nodes.length > 0 && key !== lastAutoFitKey && !lastAutoFitKey.startsWith(`${graph.id}:${String(ctrl.subgraphStack.length)}:`)) {
      lastAutoFitKey = key;
      const w = hostEl.clientWidth;
      const h = hostEl.clientHeight;
      untrack(() => {
        ctrl.fitToStage(graph, w, h);
      });
    }
  });

  $effect(() => {
    void graph.nodes;
    void graph.edges;
    void catalog;
    const raf = requestAnimationFrame(() => measureSockets());
    return () => cancelAnimationFrame(raf);
  });

  function resolveSocketPos(nodeId: string, side: 'in' | 'out', portId: string): CanvasPoint | null {
    const node = graph.nodes.find((n) => n.id === nodeId);
    if (node === undefined) return null;
    if (!node.collapsed) {
      const offset = socketOffsets.get(`${nodeId}:${side}:${portId}`);
      if (offset !== undefined) {
        return { x: node.ui.x + offset.x, y: node.ui.y + offset.y };
      }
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
      const typeId = outPort?.type_id ?? (edge.kind === 'flow' ? 'flow' : edge.kind === 'tool' ? 'tool' : edge.kind === 'skill' ? 'skill' : 'json');
      const tone = src !== undefined && isBranchFlowPort(src.kind, typeId) ? portSemanticTone(edge.from_port, typeId) : null;
      const srcStep = stepByNodeId.get(edge.from);
      const chosen = srcStep !== undefined && srcStep.selected_ports.includes(edge.from_port);
      const dimmed = readOnly && srcStep !== undefined && edge.kind === 'flow' && !chosen;
      const connSelected = ctrl.selectedNodes.has(edge.from) || ctrl.selectedNodes.has(edge.to);
      out.push({
        edge,
        path: cubicBezierPath(fromPt, toPt),
        mid: cubicBezierMidpoint(fromPt, toPt),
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

  function onStagePointerDown(event: PointerEvent): void {
    if (hostEl === null) return;
    if (event.button === 1 || (event.button === 0 && (event.altKey || ctrl.toolMode === 'pan'))) {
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

  function onStageDoubleClick(event: MouseEvent): void {
    if (readOnly || hostEl === null) return;
    const target = event.target as HTMLElement | null;
    if (target?.closest('.eliv-wf-node, .eliv-wf-group, .eliv-wf-float-bar, .eliv-wf-hud-br, .eliv-wf-crumb') !== null) {
      return;
    }
    const rect = hostEl.getBoundingClientRect();
    const world = screenToWorld({ x: event.clientX - rect.left, y: event.clientY - rect.top }, ctrl.viewport);
    onRequestAddNode?.(world);
  }

  function onStageKeyDown(event: KeyboardEvent): void {
    if (event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement || event.target instanceof HTMLSelectElement) {
      return;
    }
    const mod = event.ctrlKey || event.metaKey;
    const k = event.key.toLowerCase();
    if (k === 'f' && !mod) {
      ctrl.fitToStage(graph, stageWidth, stageHeight);
      return;
    }
    if (k === 'm' && !mod) {
      ctrl.showMinimap = !ctrl.showMinimap;
      return;
    }
    if (readOnly) return;
    if (k === 'v' && !mod) ctrl.toolMode = 'select';
    else if (k === 'h' && !mod) ctrl.toolMode = 'pan';
    else if (event.key === 'Delete' || event.key === 'Backspace') {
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
    } else if (event.shiftKey && k === 'a') {
      event.preventDefault();
      onRequestAddNode?.(screenToWorld({ x: stageWidth / 2, y: stageHeight / 2 }, ctrl.viewport));
    }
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
  data-tool={ctrl.toolMode}
  data-panning={ctrl.isPanning ? '' : undefined}
  data-wiring={ctrl.wireDrag !== null ? '' : undefined}
  data-wires-hidden={!ctrl.showWires ? '' : undefined}
  onpointerdown={onStagePointerDown}
  onpointermove={(e) => hostEl && ctrl.onPointerMove(e, hostEl.getBoundingClientRect(), graph, emitChange)}
  onpointerup={() => ctrl.onPointerUp(graph, catalog, readOnly ? undefined : onDropEmptyWire)}
  ondblclick={onStageDoubleClick}
  onwheel={(e) => hostEl && ctrl.onWheel(e, hostEl.getBoundingClientRect())}
  onkeydown={onStageKeyDown}
>
  <CanvasHud
    {graph}
    {ctrl}
    {readOnly}
    {stageWidth}
    {stageHeight}
    rootName={rootName || graph.name}
    {onJumpBreadcrumb}
  />

  {#if !readOnly}
    <CanvasSelectionBar
      {graph}
      {catalog}
      {ctrl}
      {stageWidth}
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
      <div
        class="eliv-wf-group"
        style:left={`${String(group.x)}px`}
        style:top={`${String(group.y)}px`}
        style:width={`${String(group.width)}px`}
        style:height={`${String(group.height)}px`}
        data-color={normalizeNodeColorKey(group.color) ?? undefined}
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
              if (hostEl !== null) ctrl.startResize(e, hostEl.getBoundingClientRect(), 'group', group.id, group.width, group.height);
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
            stroke-width={item.chosen || item.selected || item.hovered ? 3.2 : item.connSelected ? 2.8 : item.edge.kind === 'flow' ? 2.4 : 2}
            stroke-dasharray={item.edge.kind === 'tool' ? '5 4' : item.edge.kind === 'skill' ? '3 4' : undefined}
            opacity={item.dimmed ? 0.18 : 1}
          />
          <circle
            class="eliv-wf-edge-mid"
            cx={item.mid.x}
            cy={item.mid.y}
            r={item.hovered || item.selected ? 4 : 2.8}
            fill={stroke}
            opacity={item.dimmed ? 0.18 : 1}
          />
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
          />
        </g>
      {/each}
      {#if ctrl.wireDrag !== null}
        <path
          d={cubicBezierPath(ctrl.wireDrag.startWorld, ctrl.wireDrag.cursorWorld)}
          fill="none"
          stroke={portColorVar(ctrl.wireDrag.typeId)}
          stroke-width="2.4"
          stroke-dasharray="6 4"
        />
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
          if (readOnly) ctrl.selectSingleNode(node.id, false);
          else if (hostEl !== null) ctrl.startNodeDrag(e, hostEl.getBoundingClientRect(), graph, node.id, false);
        }}
        onStartResize={(e, w, h) => {
          if (hostEl !== null) ctrl.startResize(e, hostEl.getBoundingClientRect(), 'node', node.id, w, h);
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
          const rect = hostEl.getBoundingClientRect();
          const btnRect = (e.currentTarget as HTMLElement).getBoundingClientRect();
          const startWorld = screenToWorld(
            { x: btnRect.left + btnRect.width / 2 - rect.left, y: btnRect.top + btnRect.height / 2 - rect.top },
            ctrl.viewport,
          );
          ctrl.startWireDrag(side, node.id, portId, typeId, startWorld);
        }}
        onDropWire={(side, portId) => ctrl.completeWireDrop(side, node.id, portId, graph, catalog, emitChange)}
        onHoverSocket={handleHoverSocket}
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
      <span>{ctrl.hoveredSocket.side === 'input' ? 'Input' : 'Output'}: {ctrl.hoveredSocket.label}</span>
      <span class="eliv-wf-socket-tip-type">{ctrl.hoveredSocket.typeId.toUpperCase()}</span>
    </div>
  {/if}
</div>
