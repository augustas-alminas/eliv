<script lang="ts">
  import { GraphCanvas, screenToWorld, type GraphNodeModel, type GraphPoint, type GraphWireDraft } from 'veil-graph';
  import { Button, ContextMenu, ContextMenuControl, Icon, Status } from 'veil-ui';
  import {
    canConnectWorkflowPorts,
    findNodeDescriptor,
    workflowGraphToVeilGraph,
    type GraphNode,
    type WorkflowCatalogSnapshot,
    type WorkflowGraph,
    type WorkflowRunStepRecord,
  } from '$core';
  import { buildEdgeMenu, buildGroupMenu, buildNodeMenu, buildStageMenu } from './canvas-context-menu';
  import type { CanvasControl } from './canvas-control.svelte';
  import CanvasNodeWidgets from './CanvasNodeWidgets.svelte';

  const DRAG_MIME = 'application/x-eliv-node-kind';
  const PRESET_DRAG_MIME = 'application/x-eliv-preset-id';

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
    onDropNodeKind,
    onDropPresetId,
    onSavePreset,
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
    onRequestAddNode?: (worldPos: GraphPoint, screenPos: GraphPoint) => void;
    onDropNodeKind?: (kind: string, worldPos: GraphPoint) => void;
    onDropPresetId?: (presetId: string, worldPos: GraphPoint) => void;
    onSavePreset?: () => void;
    onDropEmptyWire?: (drag: GraphWireDraft, screenPos: GraphPoint) => void;
  } = $props();

  const ctx = new ContextMenuControl();
  let wrapEl = $state<HTMLDivElement | null>(null);
  let dragOver = $state(false);

  const doc = $derived(workflowGraphToVeilGraph(graph, catalog, stepByNodeId));
  const nodeById = $derived(new Map(graph.nodes.map((n) => [n.id, n])));
  const autoFitKey = $derived(`${graph.id}:${String(ctrl.subgraphStack.length)}:${String(readOnly)}`);

  function emitChange(next: WorkflowGraph): void {
    if (!readOnly) onChange?.(next);
  }

  function menuCallbacks() {
    return {
      graph,
      doc,
      catalog,
      ctrl,
      readonly: readOnly,
      onChange: emitChange,
      onOpenInfo,
      onEnterSubgraph,
      onRequestAddNode,
      onSavePreset,
    };
  }

  function onDragOver(event: DragEvent): void {
    if (readOnly || event.dataTransfer === null) return;
    if (!event.dataTransfer.types.includes(DRAG_MIME) && !event.dataTransfer.types.includes(PRESET_DRAG_MIME)) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = 'copy';
    dragOver = true;
  }

  function onDrop(event: DragEvent): void {
    dragOver = false;
    if (readOnly || wrapEl === null || event.dataTransfer === null) return;
    const rect = wrapEl.getBoundingClientRect();
    const world = screenToWorld({ x: event.clientX - rect.left, y: event.clientY - rect.top }, ctrl.view.viewport);
    const presetId = event.dataTransfer.getData(PRESET_DRAG_MIME);
    if (presetId !== '') {
      event.preventDefault();
      onDropPresetId?.(presetId, world);
      return;
    }
    const kind = event.dataTransfer.getData(DRAG_MIME);
    if (kind === '') return;
    event.preventDefault();
    onDropNodeKind?.(kind, world);
  }

  function stepTone(status: WorkflowRunStepRecord['status']): 'ok' | 'warn' | 'fail' | 'info' | 'neutral' {
    if (status === 'succeeded') return 'ok';
    if (status === 'waiting_approval') return 'warn';
    if (status === 'failed') return 'fail';
    if (status === 'running') return 'info';
    return 'neutral';
  }

  function approvalStateOf(wfNode: GraphNode): 'gate' | 'auto' | null {
    const desc = findNodeDescriptor(catalog, wfNode.kind);
    if (desc?.side_effect_level !== 'mutating') return null;
    if (!desc.inputs.some((i) => i.id === 'require_approval')) return null;
    const req = wfNode.config['require_approval'];
    return req === false ? 'auto' : 'gate';
  }

  function hasEmbeddedSubgraph(wfNode: GraphNode): boolean {
    return (
      (wfNode.kind === 'workflow.subgraph' || wfNode.kind === 'logic.for_each') &&
      wfNode.subgraph !== undefined &&
      wfNode.subgraph !== null
    );
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  bind:this={wrapEl}
  class="eliv-wf-canvas-host"
  data-drag-over={dragOver ? '' : undefined}
  ondragover={onDragOver}
  ondragleave={() => (dragOver = false)}
  ondrop={onDrop}
>
  <GraphCanvas
    {doc}
    ctrl={ctrl.view}
    readonly={readOnly}
    {autoFitKey}
    interactions={{
      canConnect: (from, to) => canConnectWorkflowPorts(from, to, catalog),
      onMoveNodes: (nodes, groups, first) => ctrl.moveEntities(graph, nodes, groups, first, emitChange),
      onResizeEntity: (kind, id, w, h, first) => ctrl.resizeEntity(graph, kind, id, w, h, first, emitChange),
      onConnect: (fn, fp, tn, tp) => ctrl.connectPorts(graph, fn, fp, tn, tp, catalog, emitChange),
      onDropWireEmpty: (draft, screen) => onDropEmptyWire?.(draft, screen),
    }}
    onToggleCollapse={(id) => ctrl.toggleNodeCollapsed(graph, id, emitChange)}
    onCommitRename={(id, title) => ctrl.renameNode(graph, id, title, emitChange)}
    onSetTone={(tone) => ctrl.setSelectionTone(graph, tone, emitChange)}
    onSetState={(state) => ctrl.setSelectionState(graph, state, emitChange)}
    onTogglePin={() => ctrl.toggleSelectionPin(graph, emitChange)}
    onDeleteSelection={() => ctrl.deleteSelection(graph, emitChange)}
    onDisconnectEdge={(id) => ctrl.disconnectEdge(graph, id, emitChange)}
    onUndo={() => ctrl.undo(graph, emitChange)}
    onRedo={() => ctrl.redo(graph, emitChange)}
    onDuplicate={() => ctrl.duplicateSelection(graph, emitChange)}
    onDoubleClickEmpty={(world, screen) => onRequestAddNode?.(world, screen)}
    onContextMenuStage={(world, event) =>
      ctx.openEvent(event, buildStageMenu(menuCallbacks(), world, { x: event.clientX, y: event.clientY }), 'Canvas actions')}
    onContextMenuNode={(id, event) => ctx.openEvent(event, buildNodeMenu(menuCallbacks(), id), 'Node actions')}
    onContextMenuGroup={(id, event) => ctx.openEvent(event, buildGroupMenu(menuCallbacks(), id), 'Group actions')}
    onContextMenuEdge={(id, event) => ctx.openEvent(event, buildEdgeMenu(menuCallbacks(), id), 'Wire actions')}
  >
    {#snippet overlay()}
      {#if ctrl.subgraphStack.length > 0}
        <nav class="eliv-wf-crumbs" aria-label="Subgraph hierarchy">
          <button type="button" class="eliv-wf-crumb-btn" onclick={() => onJumpBreadcrumb?.(0)}>
            {rootName || 'Workflow'}
          </button>
          {#each ctrl.subgraphStack as subId, idx (subId)}
            <Icon name="chevron-right" />
            <button
              type="button"
              class="eliv-wf-crumb-btn"
              data-active={idx === ctrl.subgraphStack.length - 1 ? '' : undefined}
              onclick={() => onJumpBreadcrumb?.(idx + 1)}
            >
              {subId}
            </button>
          {/each}
        </nav>
      {/if}
    {/snippet}

    {#snippet selectionExtra()}
      {#if !readOnly && ctrl.view.selectedNodes.size >= 2}
        <Button
          variant="ghost"
          size="sm"
          icon="sort"
          onclick={() => ctrl.autoLayout(graph, catalog, emitChange, true)}
        >
          Tidy
        </Button>
        <Button variant="ghost" size="sm" icon="layers" onclick={() => ctrl.groupSelection(graph, emitChange)}>
          Group
        </Button>
        <Button
          variant="ghost"
          size="sm"
          icon="box"
          onclick={() => ctrl.packSelection(graph, catalog, emitChange)}
        >
          Subgraph
        </Button>
      {/if}
      {#if !readOnly && onSavePreset !== undefined && ctrl.view.selectedNodes.size >= 1}
        <Button variant="ghost" size="sm" icon="tag" label="Save as preset" onclick={onSavePreset} />
      {/if}
      {#if onOpenInfo !== undefined && ctrl.view.primaryNodeId !== null}
        <Button variant="ghost" size="sm" icon="sliders" label="Inspect node" onclick={onOpenInfo} />
      {/if}
    {/snippet}

    {#snippet nodeBody(vNode: GraphNodeModel)}
      {@const wfNode = nodeById.get(vNode.id)}
      {#if wfNode !== undefined}
        <CanvasNodeWidgets
          node={wfNode}
          edges={graph.edges}
          {catalog}
          readonly={readOnly}
          onConfigChange={(key, value) => ctrl.updateNodeConfig(graph, wfNode.id, key, value, emitChange)}
          onOpenBigEditor={onOpenBigEditor === undefined
            ? undefined
            : (key, label, mono) => onOpenBigEditor(wfNode.id, key, label, mono)}
        />
      {/if}
    {/snippet}

    {#snippet nodeFooter(vNode: GraphNodeModel)}
      {@const wfNode = nodeById.get(vNode.id)}
      {@const step = stepByNodeId.get(vNode.id)}
      {#if step !== undefined}
        <Status tone={stepTone(step.status)} live={step.status === 'running'}>
          {step.status.replaceAll('_', ' ')}
        </Status>
      {:else if wfNode !== undefined}
        {@const approval = approvalStateOf(wfNode)}
        {#if approval !== null}
          <Status tone={approval === 'gate' ? 'ok' : 'warn'}>
            {approval === 'gate' ? 'Approval gate' : 'Autonomous'}
          </Status>
        {/if}
        {#if hasEmbeddedSubgraph(wfNode)}
          <Button variant="ghost" size="sm" icon="layers" onclick={() => onEnterSubgraph?.(wfNode.id)}>
            Enter
          </Button>
        {/if}
      {/if}
    {/snippet}
  </GraphCanvas>
</div>

<ContextMenu control={ctx} />
