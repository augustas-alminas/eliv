<script lang="ts">
  import { GraphFlowPin } from 'veil-graph';
  import { Icon, Tag } from 'veil-ui';
  import {
    areaLabelOf,
    formatPortDisplayLabel,
    formatPortTypeLabel,
    isBranchFlowPort,
    nodeSafetyPresentation,
    partitionNodeInputs,
    partitionPortsByFlow,
    portColorVar,
    portSemanticTone,
    socketShapeFor,
    type InputSpec,
    type NodeDescriptor,
    type OutputSpec,
    type WorkflowCatalogSnapshot,
  } from '$core';
  import InlineCodeText from './InlineCodeText.svelte';

  let {
    node,
    catalog = null,
    variant = 'panel',
    autoInput = null,
    autoOutput = null,
  }: {
    node: NodeDescriptor;
    catalog?: WorkflowCatalogSnapshot | null;
    variant?: 'panel' | 'popover';
    autoInput?: InputSpec | null;
    autoOutput?: OutputSpec | null;
  } = $props();

  const safety = $derived(nodeSafetyPresentation(node));
  const partitioned = $derived(partitionNodeInputs(node.inputs));

  const miniInputs = $derived.by((): readonly InputSpec[] => {
    const base = partitioned.wired.slice(0, 4);
    if (autoInput !== null && !base.some((i) => i.id === autoInput.id)) {
      return [...base, autoInput];
    }
    return base;
  });

  const miniOutputs = $derived(node.outputs.slice(0, 5));
  const miniLanes = $derived(partitionPortsByFlow(miniInputs, miniOutputs));
  const hasMiniFlow = $derived(
    miniLanes.flowInputs.length > 0 ||
      miniLanes.flowOutputs.length > 0 ||
      node.dynamic_outputs === 'agent_exit_ports' ||
      node.dynamic_outputs === 'router_branches',
  );
  const hasMiniData = $derived(miniLanes.dataInputs.length > 0 || miniLanes.dataOutputs.length > 0);
  const extraOutputsCount = $derived(Math.max(0, node.outputs.length - miniOutputs.length));
  const dynamicHint = $derived(
    node.dynamic_outputs === 'agent_exit_ports'
      ? 'Named Exit Ports configured per agent'
      : node.dynamic_outputs === 'router_branches'
        ? 'One flow branch per configured rule'
        : node.dynamic_outputs === 'subgraph_boundary'
          ? 'Auto-exposed from inner subgraph ports'
          : null,
  );

  function shapeOf(typeId: string): 'circle' | 'square' | 'diamond' {
    return socketShapeFor(typeId, catalog);
  }

  function outputPortColor(out: OutputSpec): string {
    const tone = isBranchFlowPort(node.kind, out.type_id) ? portSemanticTone(out.id, out.type_id) : null;
    return portColorVar(out.type_id, tone);
  }
</script>

<div class="eliv-wf-prev" data-variant={variant}>
  <div class="eliv-wf-prev-head">
    <div class="eliv-wf-prev-meta">
      <span class="eliv-wf-prev-cat" data-cat={node.category}>
        <span class="eliv-wf-browser-cat-bar"></span>
        <span>{areaLabelOf(node)}</span>
        <span class="eliv-wf-prev-sep">/</span>
        <span>{node.category}</span>
      </span>
      <Tag face="ui" tone={safety.tone}>{safety.label}</Tag>
    </div>

    <div class="eliv-wf-prev-title-row">
      <div class="eliv-wf-prev-title">{node.label}</div>
      <div class="eliv-wf-prev-kind">{node.kind}</div>
    </div>
  </div>

  <p class="eliv-wf-prev-desc">
    <InlineCodeText text={node.description} />
  </p>

  <div class="eliv-wf-mini-stage">
    <div class="eliv-wf-mini-node">
      <div class="eliv-wf-mini-head" data-cat={node.category}>
        <span class="eliv-wf-browser-cat-bar"></span>
        <span>{node.label}</span>
      </div>

      {#if hasMiniFlow}
        <div class="eliv-wf-mini-flow" data-bordered={hasMiniData ? '' : undefined}>
          <div class="eliv-wf-mini-col">
            {#each miniLanes.flowInputs as inp (inp.id)}
              {@const auto = autoInput?.id === inp.id}
              <span class="eliv-wf-mini-port" data-flow="" data-auto={auto ? '' : undefined}>
                <span class="eliv-wf-mini-pin">
                  <GraphFlowPin filled={auto} color={auto ? 'var(--vl-ok-dot)' : portColorVar(inp.type_id)} />
                </span>
                <span>{formatPortDisplayLabel(inp, 'input')}{auto ? ' ←' : ''}</span>
              </span>
            {/each}
          </div>
          <div class="eliv-wf-mini-col" data-out="">
            {#each miniLanes.flowOutputs as out (out.id)}
              {@const auto = autoOutput?.id === out.id}
              <span class="eliv-wf-mini-port" data-flow="" data-auto={auto ? '' : undefined}>
                <span>{auto ? '→ ' : ''}{formatPortDisplayLabel(out, 'output')}</span>
                <span class="eliv-wf-mini-pin">
                  <GraphFlowPin filled={auto} color={auto ? 'var(--vl-ok-dot)' : outputPortColor(out)} />
                </span>
              </span>
            {/each}
            {#if node.dynamic_outputs === 'agent_exit_ports' || node.dynamic_outputs === 'router_branches'}
              <span class="eliv-wf-mini-more">+ branch exits</span>
            {/if}
          </div>
        </div>
      {/if}

      {#if hasMiniData}
        <div class="eliv-wf-mini-ports">
          <div class="eliv-wf-mini-col">
            {#each miniLanes.dataInputs as inp (inp.id)}
              {@const auto = autoInput?.id === inp.id}
              <span class="eliv-wf-mini-port" data-auto={auto ? '' : undefined}>
                <span
                  class="eliv-wf-mini-dot"
                  data-shape={shapeOf(inp.type_id)}
                  style:border-color={auto ? 'var(--vl-ok-dot)' : portColorVar(inp.type_id)}
                  style:background={auto ? 'var(--vl-ok-dot)' : undefined}
                ></span>
                <span>{inp.label}{auto ? ' ←' : ''}</span>
              </span>
            {/each}
          </div>
          <div class="eliv-wf-mini-col" data-out="">
            {#each miniLanes.dataOutputs as out (out.id)}
              {@const auto = autoOutput?.id === out.id}
              <span class="eliv-wf-mini-port" data-auto={auto ? '' : undefined}>
                <span>{auto ? '→ ' : ''}{out.label}</span>
                <span
                  class="eliv-wf-mini-dot"
                  data-shape={shapeOf(out.type_id)}
                  style:border-color={auto ? 'var(--vl-ok-dot)' : outputPortColor(out)}
                  style:background={auto ? 'var(--vl-ok-dot)' : undefined}
                ></span>
              </span>
            {/each}
            {#if extraOutputsCount > 0}
              <span class="eliv-wf-mini-more">+{String(extraOutputsCount)} more</span>
            {/if}
          </div>
        </div>
      {/if}
    </div>
  </div>

  {#if node.doc_bullets.length > 0}
    <ul class="eliv-wf-prev-notes">
      {#each node.doc_bullets as bullet (bullet)}
        <li><InlineCodeText text={bullet} /></li>
      {/each}
    </ul>
  {/if}

  {#if variant === 'panel'}
    {#if node.inputs.length > 0}
      <div class="eliv-wf-prev-section">
        <div class="eliv-wf-prev-sec-head">
          <span>Inputs</span>
          <span>{String(node.inputs.length)}</span>
        </div>
        <div class="eliv-wf-prev-ports">
          {#each node.inputs as inp (inp.id)}
            <div class="eliv-wf-prev-port-row">
              <div class="eliv-wf-prev-port-top">
                <span class="eliv-wf-prev-port-lead">
                  {#if inp.mode === 'policy_static'}
                    <span class="eliv-wf-prev-lock"><Icon name="lock" /></span>
                  {:else if inp.type_id === 'flow'}
                    <span class="eliv-wf-mini-pin">
                      <GraphFlowPin color={portColorVar(inp.type_id)} />
                    </span>
                  {:else}
                    <span
                      class="eliv-wf-mini-dot"
                      data-shape={shapeOf(inp.type_id)}
                      style:border-color={portColorVar(inp.type_id)}
                    ></span>
                  {/if}
                  <span class="eliv-wf-prev-port-name">{formatPortDisplayLabel(inp, 'input')}</span>
                </span>
                <span class="eliv-wf-prev-port-type">
                  {inp.mode === 'policy_static' ? 'policy' : formatPortTypeLabel(inp.type_id)}
                </span>
              </div>
              {#if inp.doc !== ''}
                <div class="eliv-wf-prev-port-doc"><InlineCodeText text={inp.doc} /></div>
              {/if}
            </div>
          {/each}
        </div>
      </div>
    {/if}

    {#if node.outputs.length > 0 || dynamicHint !== null}
      <div class="eliv-wf-prev-section">
        <div class="eliv-wf-prev-sec-head">
          <span>Outputs</span>
          <span>{String(node.outputs.length)}{dynamicHint !== null ? '+' : ''}</span>
        </div>
        <div class="eliv-wf-prev-ports">
          {#each node.outputs as out (out.id)}
            <div class="eliv-wf-prev-port-row">
              <div class="eliv-wf-prev-port-top">
                <span class="eliv-wf-prev-port-lead">
                  {#if out.type_id === 'flow'}
                    <span class="eliv-wf-mini-pin">
                      <GraphFlowPin color={outputPortColor(out)} />
                    </span>
                  {:else}
                    <span
                      class="eliv-wf-mini-dot"
                      data-shape={shapeOf(out.type_id)}
                      style:border-color={outputPortColor(out)}
                    ></span>
                  {/if}
                  <span class="eliv-wf-prev-port-name">{formatPortDisplayLabel(out, 'output')}</span>
                </span>
                <span class="eliv-wf-prev-port-type">{formatPortTypeLabel(out.type_id)}</span>
              </div>
              {#if out.doc !== ''}
                <div class="eliv-wf-prev-port-doc"><InlineCodeText text={out.doc} /></div>
              {/if}
            </div>
          {/each}
          {#if dynamicHint !== null}
            <div class="eliv-wf-prev-port-doc">{dynamicHint}.</div>
          {/if}
        </div>
      </div>
    {/if}
  {:else if partitioned.params.length > 0 || partitioned.policy.length > 0}
    <div class="eliv-wf-prev-compact-meta">
      {#if partitioned.params.length > 0}
        <span>{String(partitioned.params.length)} configurable {partitioned.params.length === 1 ? 'field' : 'fields'}</span>
      {/if}
      {#if partitioned.policy.length > 0}
        <span>{String(partitioned.policy.length)} policy {partitioned.policy.length === 1 ? 'guard' : 'guards'}</span>
      {/if}
    </div>
  {/if}
</div>
