<script lang="ts">
  import { Icon } from 'veil-ui';
  import {
    canConnectTypes,
    formatPortDisplayLabel,
    isBranchFlowPort,
    normalizeNodeColorKey,
    partitionPortsByFlow,
    portColorVar,
    portSemanticTone,
    resolveNodeInputs,
    resolveNodeOutputs,
    socketShapeFor,
    type GraphEdge,
    type GraphNode,
    type ResolvedInputPort,
    type ResolvedOutputPort,
    type WorkflowCatalogSnapshot,
    type WorkflowRunStepRecord,
  } from '$core';
  import type { WireDragState } from './canvas-control.svelte';
  import CanvasNodeWidgets from './CanvasNodeWidgets.svelte';
  import FlowPinIcon from './FlowPinIcon.svelte';

  let {
    node,
    nodes,
    catalog,
    edges,
    selected,
    readOnly,
    renaming,
    wireDrag,
    stepRecord = null,
    onPointerDownNode,
    onStartResize,
    onToggleCollapse,
    onStartRename,
    onCommitRename,
    onConfigChange,
    onAddBranch,
    onOpenBigEditor,
    onOpenInspector,
    onStartWire,
    onHoverSocket,
    onEnterSubgraph,
    onContextMenu,
  }: {
    node: GraphNode;
    nodes: readonly GraphNode[];
    catalog: WorkflowCatalogSnapshot | null;
    edges: readonly GraphEdge[];
    selected: boolean;
    readOnly: boolean;
    renaming: boolean;
    wireDrag: WireDragState | null;
    stepRecord?: WorkflowRunStepRecord | null;
    onPointerDownNode: (event: PointerEvent) => void;
    onStartResize: (event: PointerEvent, currentWidth: number, currentHeight: number) => void;
    onToggleCollapse: () => void;
    onStartRename: () => void;
    onCommitRename: (label: string) => void;
    onConfigChange: (key: string, value: unknown) => void;
    onAddBranch: () => void;
    onOpenBigEditor?: ((key: string, label: string, mono: boolean) => void) | undefined;
    onOpenInspector?: (() => void) | undefined;
    onStartWire: (side: 'from_output' | 'from_input', portId: string, typeId: string, event: PointerEvent) => void;
    onHoverSocket: (el: HTMLElement | null, side: 'input' | 'output', label: string, typeId: string) => void;
    onEnterSubgraph?: (() => void) | undefined;
    onContextMenu?: ((event: MouseEvent) => void) | undefined;
  } = $props();

  let cardEl = $state<HTMLDivElement | null>(null);
  let draftLabel = $state('');

  const inputs = $derived(resolveNodeInputs(node, catalog));
  const topInputs = $derived(inputs.filter((i) => i.mode === 'wire_only'));
  const outputs = $derived(resolveNodeOutputs(node, catalog));
  const lanes = $derived(partitionPortsByFlow(topInputs, outputs));
  const hasFlowBand = $derived(
    lanes.flowInputs.length > 0 || lanes.flowOutputs.length > 0 || node.kind === 'agent' || node.kind === 'logic.router',
  );
  const hasDataPorts = $derived(lanes.dataInputs.length > 0 || lanes.dataOutputs.length > 0);
  const width = $derived(node.ui.width ?? (node.kind === 'agent' ? 292 : 268));
  const colorKey = $derived(normalizeNodeColorKey(node.color));

  $effect(() => {
    if (renaming) draftLabel = node.label;
  });

  function isInputConnected(portId: string): boolean {
    return edges.some((e) => e.to === node.id && e.to_port === portId);
  }

  function isOutputConnected(portId: string): boolean {
    return edges.some((e) => e.from === node.id && e.from_port === portId);
  }

  function shapeOf(typeId: string): string {
    return socketShapeFor(typeId, catalog);
  }

  function socketCompat(side: 'input' | 'output', typeId: string): boolean | null {
    if (wireDrag === null || wireDrag.nodeId === node.id) return null;
    if (side === 'input' && wireDrag.side === 'from_output') {
      return canConnectTypes(wireDrag.typeId, typeId, catalog);
    }
    if (side === 'output' && wireDrag.side === 'from_input') {
      return canConnectTypes(typeId, wireDrag.typeId, catalog);
    }
    return false;
  }

  function isSnapped(side: 'input' | 'output', portId: string): boolean {
    return wireDrag?.snapTarget?.nodeId === node.id && wireDrag.snapTarget.side === side && wireDrag.snapTarget.portId === portId;
  }

  const agentSummary = $derived.by(() => {
    const runner = typeof node.config['runner'] === 'string' ? node.config['runner'] : 'direct_api';
    const parts: string[] = [];
    if (typeof node.config['max_turns'] === 'number') parts.push(`≤${String(node.config['max_turns'])} turns`);
    if (typeof node.config['context_mode'] === 'string' && node.config['context_mode'] !== '') {
      parts.push(node.config['context_mode']);
    }
    if (typeof node.config['timeout_secs'] === 'number') parts.push(`${String(node.config['timeout_secs'])}s`);
    return { runner, limits: parts.length > 0 ? parts.join(' · ') : '+ limits' };
  });
</script>

{#snippet inputPortRow(inp: ResolvedInputPort)}
  {@const connected = isInputConnected(inp.id)}
  {@const isFlow = inp.type_id === 'flow'}
  {@const displayLabel = formatPortDisplayLabel(inp, 'input')}
  {@const color = portColorVar(inp.type_id)}
  {@const compat = socketCompat('input', inp.type_id)}
  {@const snapped = isSnapped('input', inp.id)}
  <div class="eliv-wf-port-row">
    <button
      type="button"
      class={isFlow ? 'eliv-wf-socket eliv-wf-socket-flow' : 'eliv-wf-socket'}
      data-side="input"
      data-socket-key={`${node.id}:in:${inp.id}`}
      data-shape={isFlow ? undefined : shapeOf(inp.type_id)}
      data-connected={connected ? '' : undefined}
      data-compat={compat === true ? '' : undefined}
      data-incompat={compat === false ? '' : undefined}
      data-snapped={snapped ? '' : undefined}
      style:border-color={isFlow ? undefined : color}
      style:background={isFlow ? undefined : connected ? color : 'var(--vl-surface)'}
      aria-label={isFlow ? `Run flow input: ${displayLabel}` : `Input ${displayLabel}`}
      onpointerenter={(e) => onHoverSocket(e.currentTarget, 'input', displayLabel, inp.type_id)}
      onpointerleave={() => onHoverSocket(null, 'input', displayLabel, inp.type_id)}
      onpointerdown={(e) => {
        if (readOnly) return;
        e.stopPropagation();
        onStartWire('from_input', inp.id, inp.type_id, e);
      }}
    >
      {#if isFlow}
        <FlowPinIcon
          filled={connected || snapped}
          color={snapped || compat === true ? 'var(--vl-ok-dot)' : color}
        />
      {/if}
    </button>
    <span class="eliv-wf-port-label" data-flow={isFlow ? '' : undefined}>{displayLabel}</span>
  </div>
{/snippet}

{#snippet outputPortRow(out: ResolvedOutputPort)}
  {@const connected = isOutputConnected(out.id)}
  {@const isFlow = out.type_id === 'flow'}
  {@const displayLabel = formatPortDisplayLabel(out, 'output')}
  {@const branchPill = isBranchFlowPort(node.kind, out.type_id)}
  {@const tone = branchPill ? portSemanticTone(out.id, out.type_id) : null}
  {@const color = portColorVar(out.type_id, tone)}
  {@const compat = socketCompat('output', out.type_id)}
  {@const snapped = isSnapped('output', out.id)}
  <div class="eliv-wf-port-row">
    {#if branchPill}
      <span class="eliv-wf-port-pill" data-tone={tone ?? 'accent'}>{displayLabel}</span>
    {:else}
      <span class="eliv-wf-port-label" data-flow={isFlow ? '' : undefined} data-upper={!isFlow ? '' : undefined}>
        {displayLabel}
      </span>
    {/if}
    <button
      type="button"
      class={isFlow ? 'eliv-wf-socket eliv-wf-socket-flow' : 'eliv-wf-socket'}
      data-side="output"
      data-socket-key={`${node.id}:out:${out.id}`}
      data-shape={isFlow ? undefined : shapeOf(out.type_id)}
      data-connected={connected ? '' : undefined}
      data-compat={compat === true ? '' : undefined}
      data-incompat={compat === false ? '' : undefined}
      data-snapped={snapped ? '' : undefined}
      style:border-color={isFlow ? undefined : color}
      style:background={isFlow ? undefined : connected ? color : 'var(--vl-surface)'}
      aria-label={isFlow ? `Run flow output: ${displayLabel}` : `Output ${displayLabel}`}
      onpointerenter={(e) => onHoverSocket(e.currentTarget, 'output', displayLabel, out.type_id)}
      onpointerleave={() => onHoverSocket(null, 'output', displayLabel, out.type_id)}
      onpointerdown={(e) => {
        if (readOnly) return;
        e.stopPropagation();
        onStartWire('from_output', out.id, out.type_id, e);
      }}
    >
      {#if isFlow}
        <FlowPinIcon
          filled={connected || snapped}
          color={snapped || compat === true ? 'var(--vl-ok-dot)' : color}
        />
      {/if}
    </button>
  </div>
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  bind:this={cardEl}
  class="eliv-wf-node"
  style:left={`${String(node.ui.x)}px`}
  style:top={`${String(node.ui.y)}px`}
  style:width={`${String(width)}px`}
  data-node-id={node.id}
  data-color={colorKey ?? undefined}
  data-selected={selected ? '' : undefined}
  data-state={node.state}
  data-pinned={node.pinned ? '' : undefined}
  data-collapsed={node.collapsed ? '' : undefined}
  data-step-status={stepRecord?.status ?? undefined}
  onpointerdown={(e) => {
    const target = e.target as HTMLElement | null;
    if (target?.closest('input, select, textarea, button, .eliv-wf-socket, .eliv-wf-resize') !== null) {
      return;
    }
    onPointerDownNode(e);
  }}
  oncontextmenu={(e) => {
    const target = e.target as HTMLElement | null;
    if (target?.closest('input, select, textarea') !== null) return;
    onContextMenu?.(e);
  }}
>
  <div
    class="eliv-wf-node-head"
    onpointerdown={onPointerDownNode}
    ondblclick={() => {
      if (node.kind === 'workflow.subgraph') onEnterSubgraph?.();
      else if (!readOnly) onStartRename();
    }}
  >
    <div class="eliv-wf-node-head-left">
      <button
        type="button"
        class="eliv-wf-node-collapse"
        aria-label={node.collapsed ? 'Expand node' : 'Collapse node'}
        onpointerdown={(e) => e.stopPropagation()}
        onclick={onToggleCollapse}
      >
        <Icon name={node.collapsed ? 'chevron-right' : 'chevron-down'} />
      </button>

      {#if renaming}
        <input
          class="eliv-wf-node-rename"
          aria-label="Node label"
          bind:value={draftLabel}
          onpointerdown={(e) => e.stopPropagation()}
          onblur={() => onCommitRename(draftLabel)}
          onkeydown={(e) => {
            if (e.key === 'Enter') onCommitRename(draftLabel);
            if (e.key === 'Escape') onCommitRename(node.label);
          }}
        />
      {:else}
        <span class="eliv-wf-node-title" title={`${node.label} (${node.kind})`}>{node.label}</span>
      {/if}
    </div>

    <div class="eliv-wf-node-head-right">
      {#if node.pinned}<Icon name="pin" />{/if}
      {#if node.state === 'bypass'}
        <span class="eliv-wf-state-pill">Bypassed</span>
      {:else if node.state === 'mute'}
        <span class="eliv-wf-state-pill" data-mute="">Muted</span>
      {:else if stepRecord !== null}
        <span class="eliv-wf-dot" data-status={stepRecord.status} title={stepRecord.status}></span>
      {/if}
    </div>
  </div>

  {#if !node.collapsed}
    {#if hasFlowBand}
      <div class="eliv-wf-flow-band" data-bordered={hasDataPorts || inputs.length > topInputs.length ? '' : undefined}>
        {#if lanes.flowInputs.length > 0}
          <div class="eliv-wf-port-col" data-in="">
            {#each lanes.flowInputs as inp (inp.id)}
              {@render inputPortRow(inp)}
            {/each}
          </div>
        {/if}

        {#if lanes.flowOutputs.length > 0 || (!readOnly && (node.kind === 'agent' || node.kind === 'logic.router'))}
          <div class="eliv-wf-port-col" data-out="">
            {#each lanes.flowOutputs as out (out.id)}
              {@render outputPortRow(out)}
            {/each}

            {#if !readOnly && (node.kind === 'agent' || node.kind === 'logic.router')}
              <button
                type="button"
                class="eliv-wf-port-add"
                onpointerdown={(e) => e.stopPropagation()}
                onclick={(e) => {
                  e.stopPropagation();
                  onAddBranch();
                }}
              >
                {node.kind === 'agent' ? '+ branch' : '+ rule'}
              </button>
            {/if}
          </div>
        {/if}
      </div>
    {/if}

    {#if hasDataPorts}
      <div class="eliv-wf-node-ports" data-solo={node.kind === 'workflow.subgraph' ? '' : undefined}>
        {#if lanes.dataInputs.length > 0}
          <div class="eliv-wf-port-col" data-in="">
            {#each lanes.dataInputs as inp (inp.id)}
              {@render inputPortRow(inp)}
            {/each}
          </div>
        {/if}

        {#if lanes.dataOutputs.length > 0}
          <div class="eliv-wf-port-col" data-out="">
            {#each lanes.dataOutputs as out (out.id)}
              {@render outputPortRow(out)}
            {/each}
          </div>
        {/if}
      </div>
    {/if}

    <CanvasNodeWidgets
      {node}
      {nodes}
      {inputs}
      {edges}
      {catalog}
      {readOnly}
      {wireDrag}
      {onConfigChange}
      {onOpenBigEditor}
      onStartWire={(e, portId, typeId) => onStartWire('from_input', portId, typeId, e)}
      onHoverSocket={(el, label, typeId) => onHoverSocket(el, 'input', label, typeId)}
    />

    {#if node.kind === 'agent'}
      <div class="eliv-wf-node-foot">
        <span>{agentSummary.runner}</span>
        <button
          type="button"
          class="eliv-wf-node-collapse"
          style:width="auto"
          style:padding="0 4px"
          onpointerdown={(e) => e.stopPropagation()}
          onclick={() => onOpenInspector?.()}
        >
          {agentSummary.limits}
        </button>
      </div>
    {/if}

    {#if node.kind === 'workflow.subgraph'}
      <button
        type="button"
        class="eliv-wf-subgraph-foot"
        onpointerdown={(e) => e.stopPropagation()}
        onclick={() => onEnterSubgraph?.()}
      >
        <Icon name="external" />
        <span>Enter subgraph</span>
      </button>
    {/if}
  {/if}

  {#if !readOnly && !node.collapsed}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="eliv-wf-resize"
      title="Drag to resize node"
      onpointerdown={(e) => {
        e.stopPropagation();
        onStartResize(e, width, cardEl?.offsetHeight ?? 180);
      }}
    >⌟</div>
  {/if}
</div>
