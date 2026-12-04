<script lang="ts">
  import { Icon } from 'veil-ui';
  import {
    DEFAULT_NODE_WIDTH,
    findTypeDescriptor,
    portColorVar,
    resolveNodeInputs,
    resolveNodeOutputs,
    socketWorldPosition,
    type CanvasPoint,
    type GraphEdge,
    type GraphNode,
    type WorkflowCatalogSnapshot,
    type WorkflowRunStepRecord,
  } from '$core';

  let {
    node,
    catalog,
    edges,
    selected,
    readOnly,
    renaming,
    stepRecord = null,
    onPointerDownHead,
    onToggleCollapse,
    onStartRename,
    onCommitRename,
    onStartWire,
    onDropWire,
    onEnterSubgraph,
  }: {
    node: GraphNode;
    catalog: WorkflowCatalogSnapshot | null;
    edges: readonly GraphEdge[];
    selected: boolean;
    readOnly: boolean;
    renaming: boolean;
    stepRecord?: WorkflowRunStepRecord | null;
    onPointerDownHead: (event: PointerEvent) => void;
    onToggleCollapse: () => void;
    onStartRename: () => void;
    onCommitRename: (label: string) => void;
    onStartWire: (side: 'from_output' | 'from_input', portId: string, typeId: string, pos: CanvasPoint) => void;
    onDropWire: (side: 'input' | 'output', portId: string) => void;
    onEnterSubgraph?: () => void;
  } = $props();

  const inputs = $derived(resolveNodeInputs(node, catalog));
  const outputs = $derived(resolveNodeOutputs(node, catalog));
  const rowCount = $derived(Math.max(inputs.length, outputs.length, 1));
  const width = $derived(node.ui.width ?? DEFAULT_NODE_WIDTH);
  let draftLabel = $state('');

  $effect(() => {
    if (renaming) draftLabel = node.label;
  });

  function isInputConnected(portId: string): boolean {
    return edges.some((e) => e.to === node.id && e.to_port === portId);
  }

  function isOutputConnected(portId: string): boolean {
    return edges.some((e) => e.from === node.id && e.from_port === portId);
  }

  function compactConfigValue(portId: string): string {
    const val = node.config[portId];
    if (val === undefined || val === null || val === '') return '';
    if (typeof val === 'boolean') return val ? 'on' : 'off';
    if (typeof val === 'number') return String(val);
    if (typeof val === 'string') return val.length > 18 ? `${val.slice(0, 18)}…` : val;
    if (Array.isArray(val)) return `[${String(val.length)}]`;
    return '{…}';
  }

  function shapeOf(typeId: string): string {
    return findTypeDescriptor(catalog, typeId)?.socket_shape ?? 'circle';
  }
</script>

<div
  class="eliv-wf-node"
  style:left={`${String(node.ui.x)}px`}
  style:top={`${String(node.ui.y)}px`}
  style:width={`${String(width)}px`}
  data-selected={selected ? '' : undefined}
  data-state={node.state}
  data-collapsed={node.collapsed ? '' : undefined}
  data-step-status={stepRecord?.status ?? undefined}
>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="eliv-wf-node-head"
    style:border-top={node.color ? `3px solid ${node.color}` : undefined}
    onpointerdown={onPointerDownHead}
    ondblclick={() => {
      if (node.kind === 'workflow.subgraph') onEnterSubgraph?.();
      else if (!readOnly) onStartRename();
    }}
  >
    <button
      type="button"
      class="eliv-wf-back-btn"
      style:padding="1px 3px"
      style:border="0"
      style:background="transparent"
      aria-label={node.collapsed ? 'Expand node' : 'Collapse node'}
      onclick={(e) => {
        e.stopPropagation();
        onToggleCollapse();
      }}
    >
      <Icon name={node.collapsed ? 'chevron-right' : 'chevron-down'} />
    </button>

    {#if renaming && !readOnly}
      <input
        class="eliv-wf-node-rename"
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

    {#if node.pinned}<Icon name="pin" />{/if}
    {#if node.state !== 'normal'}
      <span class="eliv-wf-inline-val">{node.state}</span>
    {:else if stepRecord !== null}
      <span class="eliv-wf-dot" data-status={stepRecord.status} title={stepRecord.status}></span>
    {/if}
  </div>

  {#if !node.collapsed}
    <div class="eliv-wf-node-body">
      {#each Array.from({ length: rowCount }, (_, i) => i) as rowIdx (rowIdx)}
        {@const inp = inputs[rowIdx]}
        {@const out = outputs[rowIdx]}
        <div class="eliv-wf-port-row">
          {#if inp !== undefined}
            {@const connected = isInputConnected(inp.id)}
            {#if inp.mode !== 'policy_static'}
              <button
                type="button"
                class="eliv-wf-socket"
                data-side="input"
                data-shape={shapeOf(inp.type_id)}
                data-hidden-rest={inp.mode === 'widget_or_wire' ? '' : undefined}
                data-connected={connected ? '' : undefined}
                style:background={portColorVar(inp.type_id)}
                title={`Input: ${inp.label} (${inp.type_id.toUpperCase()})`}
                aria-label={`Input ${inp.label}`}
                onpointerdown={(e) => {
                  if (readOnly) return;
                  e.stopPropagation();
                  onStartWire('from_input', inp.id, inp.type_id, socketWorldPosition(node, 'input', rowIdx, width));
                }}
                onpointerup={(e) => {
                  if (readOnly) return;
                  e.stopPropagation();
                  onDropWire('input', inp.id);
                }}
              ></button>
            {/if}
            <span>
              {#if inp.mode === 'policy_static'}<Icon name="lock" />{/if}
              {inp.label}
            </span>
            {#if !connected && inp.mode !== 'wire_only'}
              <span class="eliv-wf-inline-val">{compactConfigValue(inp.id)}</span>
            {/if}
          {:else}
            <span></span>
          {/if}

          {#if out !== undefined}
            {@const outConnected = isOutputConnected(out.id)}
            <span style:margin-left="auto">{out.label}</span>
            <button
              type="button"
              class="eliv-wf-socket"
              data-side="output"
              data-shape={shapeOf(out.type_id)}
              data-connected={outConnected ? '' : undefined}
              style:background={portColorVar(out.type_id)}
              title={`Output: ${out.label} (${out.type_id.toUpperCase()})`}
              aria-label={`Output ${out.label}`}
              onpointerdown={(e) => {
                if (readOnly) return;
                e.stopPropagation();
                onStartWire('from_output', out.id, out.type_id, socketWorldPosition(node, 'output', rowIdx, width));
              }}
              onpointerup={(e) => {
                if (readOnly) return;
                e.stopPropagation();
                onDropWire('output', out.id);
              }}
            ></button>
          {/if}
        </div>
      {/each}
    </div>
  {/if}
</div>
