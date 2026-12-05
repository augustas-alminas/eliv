<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Icon, Tag } from 'veil-ui';
  import {
    toneDotVar,
    type GraphCanConnect,
    type GraphEdgeModel,
    type GraphNodeModel,
    type GraphPortDef,
    type GraphWireDraft,
  } from '../core/types';
  import GraphFlowPin from './GraphFlowPin.svelte';
  import { isPortConnected, portWireState, splitNodePorts } from './node-helpers';
  import './graph-node.css';

  let {
    node,
    edges,
    selected = false,
    readonly = false,
    renaming = false,
    wireDraft = null,
    canConnect,
    onPointerDownNode,
    onContextMenu,
    onStartResize,
    onToggleCollapse,
    onStartRename,
    onCommitRename,
    onStartWire,
    onHoverSocket,
    body,
    footer,
  }: {
    node: GraphNodeModel;
    edges: readonly GraphEdgeModel[];
    selected?: boolean;
    readonly?: boolean;
    renaming?: boolean;
    wireDraft?: GraphWireDraft | null;
    canConnect?: GraphCanConnect | undefined;
    onPointerDownNode?: ((event: PointerEvent) => void) | undefined;
    onContextMenu?: ((event: MouseEvent) => void) | undefined;
    onStartResize?: ((event: PointerEvent, width: number, height: number) => void) | undefined;
    onToggleCollapse?: (() => void) | undefined;
    onStartRename?: (() => void) | undefined;
    onCommitRename?: ((title: string) => void) | undefined;
    onStartWire?: ((port: GraphPortDef, event: PointerEvent) => void) | undefined;
    onHoverSocket?: ((el: HTMLElement | null, port: GraphPortDef | null) => void) | undefined;
    body?: Snippet<[GraphNodeModel]> | undefined;
    footer?: Snippet<[GraphNodeModel]> | undefined;
  } = $props();

  let cardEl = $state<HTMLDivElement | null>(null);
  let draftTitle = $state('');
  const parts = $derived(splitNodePorts(node));
  const hasFlow = $derived(parts.flowInputs.length > 0 || parts.flowOutputs.length > 0);
  const hasData = $derived(parts.dataInputs.length > 0 || parts.dataOutputs.length > 0);

  $effect(() => {
    if (renaming) draftTitle = node.title;
  });
</script>

{#snippet socketBtn(port: GraphPortDef)}
  {@const connected = isPortConnected(node.id, port, edges)}
  {@const wState = portWireState(node.id, port, wireDraft, canConnect)}
  {@const color = toneDotVar(port.tone ?? (port.kind === 'flow' ? 'neutral' : 'info'))}
  {@const key = `${node.id}:${port.side === 'input' ? 'in' : 'out'}:${port.id}`}
  <button
    type="button"
    class="vl-g-socket"
    data-vg-socket-key={key}
    data-side={port.side}
    data-kind={port.kind}
    data-shape={port.kind === 'flow' ? 'flow' : (port.shape ?? 'circle')}
    data-connected={connected ? '' : undefined}
    data-wire-state={wState === 'idle' ? undefined : wState}
    style:--vl-g-sock-color={color}
    aria-label={`${port.side === 'input' ? 'Input' : 'Output'}: ${port.label}`}
    onpointerdown={(event) => {
      event.stopPropagation();
      if (!readonly) onStartWire?.(port, event);
    }}
    onpointerenter={(event) => onHoverSocket?.(event.currentTarget as HTMLElement, port)}
    onpointerleave={() => onHoverSocket?.(null, null)}
  >
    {#if port.kind === 'flow'}<GraphFlowPin filled={connected} {color} />{/if}
  </button>
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  bind:this={cardEl}
  class="vl-g-node"
  data-vg-node-id={node.id}
  data-tone={node.tone !== undefined && node.tone !== 'neutral' ? node.tone : undefined}
  data-state={node.state !== undefined && node.state !== 'normal' ? node.state : undefined}
  data-status={node.status !== undefined && node.status !== 'idle' ? node.status : undefined}
  data-selected={selected ? '' : undefined}
  data-collapsed={node.collapsed === true ? '' : undefined}
  data-pinned={node.pinned === true ? '' : undefined}
  style:--vl-g-x={`${String(node.x)}px`}
  style:--vl-g-y={`${String(node.y)}px`}
  style:--vl-g-w={node.width !== undefined ? `${String(node.width)}px` : undefined}
  oncontextmenu={onContextMenu}
>
  <header class="vl-g-node-head" onpointerdown={onPointerDownNode}>
    <span class="vl-g-node-head-left">
      <button
        type="button"
        class="vl-g-node-collapse"
        aria-label={node.collapsed === true ? 'Expand node' : 'Collapse node'}
        onpointerdown={(event) => event.stopPropagation()}
        onclick={onToggleCollapse}
      >
        <Icon name={node.collapsed === true ? 'chevron-right' : 'chevron-down'} />
      </button>
      {#if renaming}
        <input
          class="vl-g-node-rename"
          bind:value={draftTitle}
          onpointerdown={(event) => event.stopPropagation()}
          onblur={() => onCommitRename?.(draftTitle)}
          onkeydown={(event) => {
            if (event.key === 'Enter') onCommitRename?.(draftTitle);
            if (event.key === 'Escape') onCommitRename?.(node.title);
          }}
        />
      {:else}
        <span
          class="vl-g-node-title"
          title={node.title}
          ondblclick={(event) => {
            event.stopPropagation();
            if (!readonly) onStartRename?.();
          }}
        >{node.title}</span>
      {/if}
    </span>
    <span class="vl-g-node-head-right">
      {#if node.pinned === true}<Icon name="pin" />{/if}
      {#if node.state === 'bypass'}<Tag face="ui" tone="accent">Bypass</Tag>{/if}
      {#if node.state === 'mute'}<Tag face="ui">Mute</Tag>{/if}
      {#if node.badge !== undefined}<span class="vl-g-node-badge">{node.badge}</span>{/if}
    </span>
  </header>

  {#if node.collapsed !== true}
    {#if hasFlow}
      <div class="vl-g-flow-band">
        <div class="vl-g-port-col" data-in="">
          {#each parts.flowInputs as port (port.id)}
            <div class="vl-g-port-row">
              {@render socketBtn(port)}
              <span class="vl-g-port-label" data-flow="">{port.label}</span>
            </div>
          {/each}
        </div>
        <div class="vl-g-port-col" data-out="">
          {#each parts.flowOutputs as port (port.id)}
            <div class="vl-g-port-row">
              {#if port.pill === true}
                <Tag face="ui" tone={port.tone ?? 'neutral'}>{port.label}</Tag>
              {:else}
                <span class="vl-g-port-label" data-flow="">{port.label}</span>
              {/if}
              {@render socketBtn(port)}
            </div>
          {/each}
        </div>
      </div>
    {/if}

    {#if hasData}
      <div class="vl-g-node-ports">
        <div class="vl-g-port-col" data-in="">
          {#each parts.dataInputs as port (port.id)}
            <div class="vl-g-port-row">
              {@render socketBtn(port)}
              <span class="vl-g-port-label">{port.label}</span>
            </div>
          {/each}
        </div>
        <div class="vl-g-port-col" data-out="">
          {#each parts.dataOutputs as port (port.id)}
            <div class="vl-g-port-row">
              <span class="vl-g-port-label">{port.label}</span>
              {@render socketBtn(port)}
            </div>
          {/each}
        </div>
      </div>
    {/if}

    {#if body !== undefined}
      <div class="vl-g-node-body" onpointerdown={(event) => event.stopPropagation()}>
        {@render body(node)}
      </div>
    {/if}

    {#if footer !== undefined}
      <div class="vl-g-node-foot">{@render footer(node)}</div>
    {/if}

    {#if !readonly && onStartResize !== undefined}
      <div
        class="vl-g-node-resize"
        title="Resize node"
        onpointerdown={(event) => {
          event.stopPropagation();
          const rect = cardEl?.getBoundingClientRect();
          onStartResize(event, node.width ?? rect?.width ?? 256, node.height ?? rect?.height ?? 160);
        }}
      ></div>
    {/if}
  {/if}
</div>
