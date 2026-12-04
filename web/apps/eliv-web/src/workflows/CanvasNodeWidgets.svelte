<script lang="ts">
  import { Icon } from 'veil-ui';
  import {
    findTypeDescriptor,
    matchesPortTypeStrictly,
    portColorVar,
    portSemanticTone,
    socketShapeFor,
    type GraphEdge,
    type GraphNode,
    type ResolvedInputPort,
    type WorkflowCatalogSnapshot,
  } from '$core';
  import type { WireDragState } from './canvas-control.svelte';

  let {
    node,
    nodes,
    inputs,
    edges,
    catalog,
    readOnly,
    wireDrag,
    onConfigChange,
    onOpenBigEditor,
    onStartWire,
    onHoverSocket,
  }: {
    node: GraphNode;
    nodes: readonly GraphNode[];
    inputs: readonly ResolvedInputPort[];
    edges: readonly GraphEdge[];
    catalog: WorkflowCatalogSnapshot | null;
    readOnly: boolean;
    wireDrag: WireDragState | null;
    onConfigChange: (key: string, value: unknown) => void;
    onOpenBigEditor?: ((key: string, label: string, mono: boolean) => void) | undefined;
    onStartWire: (event: PointerEvent, portId: string, typeId: string) => void;
    onHoverSocket: (el: HTMLElement | null, label: string, typeId: string) => void;
  } = $props();

  const stop = (e: Event): void => {
    e.stopPropagation();
  };

  function findInput(id: string): ResolvedInputPort | undefined {
    return inputs.find((i) => i.id === id);
  }

  function incomingEdge(portId: string): GraphEdge | undefined {
    return edges.find((e) => e.to === node.id && e.to_port === portId);
  }

  function sourceLabel(edge: GraphEdge): string {
    const src = nodes.find((n) => n.id === edge.from);
    return `← ${src?.label ?? edge.from}.${edge.from_port}`;
  }

  function strVal(key: string, fallback = ''): string {
    const v = node.config[key];
    return typeof v === 'string' ? v : fallback;
  }

  function numVal(key: string, fallback = 0): number {
    const v = node.config[key];
    return typeof v === 'number' && Number.isFinite(v) ? v : fallback;
  }

  function boolVal(key: string, fallback = false): boolean {
    const v = node.config[key];
    return typeof v === 'boolean' ? v : fallback;
  }

  function enumOptions(typeId: string, fallback: readonly string[]): readonly { readonly value: string; readonly label: string }[] {
    const opts = findTypeDescriptor(catalog, typeId)?.options;
    if (opts !== undefined && opts.length > 0) {
      return opts.map((o) => ({ value: o.value, label: o.label }));
    }
    return fallback.map((v) => ({ value: v, label: v }));
  }

  function isCompat(typeId: string): boolean | null {
    if (wireDrag === null || wireDrag.side !== 'from_output' || wireDrag.nodeId === node.id) return null;
    return matchesPortTypeStrictly(wireDrag.typeId, typeId, catalog);
  }

  function shapeOf(typeId: string): string {
    return socketShapeFor(typeId, catalog);
  }

  function routerBranches(): readonly { readonly port: string; readonly expr: string; readonly idx: number }[] {
    const raw = node.config['branches'];
    if (!Array.isArray(raw)) return [];
    const out: { readonly port: string; readonly expr: string; readonly idx: number }[] = [];
    for (let i = 0; i < raw.length; i += 1) {
      const item = raw[i];
      if (typeof item === 'object' && item !== null) {
        const rec = item as Readonly<Record<string, unknown>>;
        const port = typeof rec['port'] === 'string' ? rec['port'] : `rule_${String(i + 1)}`;
        const expr = typeof rec['expr'] === 'string' ? rec['expr'] : '';
        out.push({ port, expr, idx: i });
      }
    }
    return out;
  }

  function updateRouterExpr(idx: number, expr: string): void {
    const raw: readonly unknown[] = Array.isArray(node.config['branches']) ? node.config['branches'] : [];
    const next: unknown[] = [];
    for (let i = 0; i < raw.length; i += 1) {
      const item = raw[i];
      if (i === idx && typeof item === 'object' && item !== null) {
        next.push({ ...(item as Readonly<Record<string, unknown>>), expr });
      } else {
        next.push(item);
      }
    }
    onConfigChange('branches', next);
  }

  const hasWidgets = $derived(node.kind !== 'workflow.subgraph' && node.kind !== 'subgraph.input' && node.kind !== 'subgraph.output');
</script>

{#snippet paramSocket(port: ResolvedInputPort | undefined, topOffset?: string)}
  {#if port !== undefined && port.mode === 'widget_or_wire'}
    {@const edge = incomingEdge(port.id)}
    {@const compat = isCompat(port.type_id)}
    {@const snapped = wireDrag?.snapTarget?.nodeId === node.id && wireDrag.snapTarget.side === 'input' && wireDrag.snapTarget.portId === port.id}
    {@const color = portColorVar(port.type_id)}
    <button
      type="button"
      class="eliv-wf-socket"
      data-side="input"
      data-param=""
      data-socket-key={`${node.id}:in:${port.id}`}
      data-shape={shapeOf(port.type_id)}
      data-connected={edge !== undefined ? '' : undefined}
      data-compat={compat === true ? '' : undefined}
      data-incompat={compat === false ? '' : undefined}
      data-snapped={snapped ? '' : undefined}
      style:top={topOffset}
      style:border-color={color}
      style:background={edge !== undefined ? color : 'var(--vl-surface)'}
      aria-label={`Input ${port.label}`}
      onpointerenter={(e) => onHoverSocket(e.currentTarget, port.label, port.type_id)}
      onpointerleave={() => onHoverSocket(null, port.label, port.type_id)}
      onpointerdown={(e) => {
        if (readOnly) return;
        e.stopPropagation();
        onStartWire(e, port.id, port.type_id);
      }}
    ></button>
  {/if}
{/snippet}

{#snippet textRow(key: string, label: string, placeholder: string, mono = false)}
  {@const port = findInput(key)}
  {@const edge = incomingEdge(key)}
  <div class="eliv-wf-w-row">
    {@render paramSocket(port)}
    <span class="eliv-wf-w-lbl" title={label}>{label}</span>
    {#if edge !== undefined}
      <div class="eliv-wf-w-wired" title={sourceLabel(edge)}><span>{sourceLabel(edge)}</span></div>
    {:else}
      <input
        class="eliv-wf-w-input"
        data-mono={mono ? '' : undefined}
        value={strVal(key)}
        {placeholder}
        disabled={readOnly}
        onpointerdown={stop}
        onchange={(e) => onConfigChange(key, e.currentTarget.value)}
      />
    {/if}
  </div>
{/snippet}

{#snippet selectRow(key: string, label: string, typeId: string, fallback: readonly string[], showLabel = true)}
  {@const port = findInput(key)}
  {@const edge = incomingEdge(key)}
  {@const opts = enumOptions(typeId, fallback)}
  <div class="eliv-wf-w-row">
    {@render paramSocket(port)}
    {#if showLabel}<span class="eliv-wf-w-lbl" title={label}>{label}</span>{/if}
    {#if edge !== undefined}
      <div class="eliv-wf-w-wired"><span>{sourceLabel(edge)}</span></div>
    {:else}
      <select
        class="eliv-wf-w-select"
        aria-label={label}
        value={strVal(key, opts[0]?.value ?? '')}
        disabled={readOnly}
        onpointerdown={stop}
        onchange={(e) => onConfigChange(key, e.currentTarget.value)}
      >
        {#each opts as opt (opt.value)}
          <option value={opt.value}>{opt.label}</option>
        {/each}
      </select>
    {/if}
  </div>
{/snippet}

{#snippet stepperRow(key: string, label: string, step: number, min: number | null, fallback: number)}
  {@const port = findInput(key)}
  {@const edge = incomingEdge(key)}
  {@const val = numVal(key, fallback)}
  <div class="eliv-wf-w-row">
    {@render paramSocket(port)}
    <span class="eliv-wf-w-lbl" title={label}>{label}</span>
    {#if edge !== undefined}
      <div class="eliv-wf-w-wired"><span>{sourceLabel(edge)}</span></div>
    {:else}
      <div class="eliv-wf-w-stepper">
        <button
          type="button"
          class="eliv-wf-w-step-btn"
          disabled={readOnly}
          onpointerdown={stop}
          onclick={() => onConfigChange(key, min === null ? val - step : Math.max(min, val - step))}
        >−</button>
        <input
          class="eliv-wf-w-step-val"
          aria-label={label}
          value={String(val)}
          disabled={readOnly}
          onpointerdown={stop}
          onchange={(e) => {
            const parsed = Number(e.currentTarget.value);
            if (Number.isFinite(parsed)) onConfigChange(key, min === null ? parsed : Math.max(min, parsed));
          }}
        />
        <button
          type="button"
          class="eliv-wf-w-step-btn"
          disabled={readOnly}
          onpointerdown={stop}
          onclick={() => onConfigChange(key, val + step)}
        >+</button>
      </div>
    {/if}
  </div>
{/snippet}

{#snippet checkRow(key: string, label: string, fallback = false)}
  {@const port = findInput(key)}
  {@const edge = incomingEdge(key)}
  <div class="eliv-wf-w-row">
    {@render paramSocket(port)}
    {#if edge !== undefined}
      <span class="eliv-wf-w-lbl">{label}</span>
      <div class="eliv-wf-w-wired"><span>{sourceLabel(edge)}</span></div>
    {:else}
      <label class="eliv-wf-w-check" onpointerdown={stop}>
        <input
          type="checkbox"
          checked={boolVal(key, fallback)}
          disabled={readOnly}
          onchange={(e) => onConfigChange(key, e.currentTarget.checked)}
        />
        <span>{label}</span>
      </label>
    {/if}
  </div>
{/snippet}

{#snippet areaField(key: string, label: string, placeholder: string, mono = false)}
  {@const port = findInput(key)}
  {@const edge = incomingEdge(key)}
  <div class="eliv-wf-w-area-wrap">
    {@render paramSocket(port, '9px')}
    {#if edge !== undefined}
      <div class="eliv-wf-w-row">
        <span class="eliv-wf-w-lbl">{label}</span>
        <div class="eliv-wf-w-wired"><span>{sourceLabel(edge)}</span></div>
      </div>
    {:else}
      <div class="eliv-wf-w-area-bar">
        <span class="eliv-wf-w-area-name">{label}</span>
        {#if !readOnly && onOpenBigEditor !== undefined}
          <button
            type="button"
            class="eliv-wf-w-pop-btn"
            title={'Open Big Editor with {{variable}} chips'}
            onpointerdown={stop}
            onclick={() => onOpenBigEditor(key, label, mono)}
          >
            <Icon name="external" />
          </button>
        {/if}
      </div>
      <textarea
        class="eliv-wf-w-textarea"
        data-mono={mono ? '' : undefined}
        aria-label={label}
        rows={3}
        {placeholder}
        value={strVal(key)}
        disabled={readOnly}
        onpointerdown={stop}
        onchange={(e) => onConfigChange(key, e.currentTarget.value)}
      ></textarea>
    {/if}
  </div>
{/snippet}

{#snippet safetyPill()}
  {@const req = boolVal('require_approval', true)}
  <button
    type="button"
    class="eliv-wf-w-safety"
    data-auto={!req ? '' : undefined}
    disabled={readOnly}
    onpointerdown={stop}
    onclick={() => onConfigChange('require_approval', !req)}
  >
    <span>{req ? '● Waiting approval gate' : '● Autonomous execution'}</span>
    <span>{req ? 'safe' : 'opt-in'}</span>
  </button>
{/snippet}

{#if hasWidgets}
  <div class="eliv-wf-node-widgets">
    {#if node.kind === 'agent'}
      {@render selectRow('runner', 'runner', 'agent_runner', ['direct_api', 'local_pty'])}
      {@render textRow('model', 'model', 'Backend default', true)}
      {@render areaField('instructions', 'instructions', 'Agent instructions & {{variables}}…')}
    {:else if node.kind === 'trigger.schedule'}
      {@render textRow('cron', 'cron', '30 6 * * MON-FRI', true)}
      {@render checkRow('catch_up_latest', 'Catch up latest missed run', false)}
    {:else if node.kind === 'trigger.action'}
      {@render textRow('prompt_label', 'prompt', 'Describe task…')}
      {@render checkRow('agent_callable', 'Agent-callable (policy)', false)}
    {:else if node.kind === 'trigger.github_pr'}
      {@render textRow('repo', 'repo', 'owner/repo (auto)', true)}
      {@render stepperRow('poll_interval_secs', 'poll (s)', 15, 15, 120)}
      {@render checkRow('ignore_drafts', 'Ignore draft PRs', true)}
    {:else if node.kind === 'trigger.poll_command'}
      {@render textRow('command', 'cmd', 'git status --porcelain', true)}
      {@render stepperRow('poll_interval_secs', 'poll (s)', 15, 15, 120)}
    {:else if node.kind === 'tool.builtin'}
      {@render selectRow('tool', 'Tool', 'builtin_tool', ['fs.workspace', 'git.read', 'gh.pr.read'], false)}
    {:else if node.kind === 'tool.custom'}
      {@render textRow('command', 'cmd', 'Tool command…', true)}
    {:else if node.kind === 'skill.card'}
      {@render areaField('body', 'playbook', 'Skill checklist Markdown…')}
    {:else if node.kind === 'logic.router'}
      {#each routerBranches() as br (br.idx)}
        <div class="eliv-wf-w-row">
          <span class="eliv-wf-port-pill" data-tone={portSemanticTone(br.port, 'flow') ?? 'info'}>{br.port}</span>
          <input
            class="eliv-wf-w-input"
            data-mono=""
            aria-label={`Rule for ${br.port}`}
            value={br.expr}
            disabled={readOnly}
            onpointerdown={stop}
            onchange={(e) => updateRouterExpr(br.idx, e.currentTarget.value)}
          />
        </div>
      {/each}
    {:else if node.kind === 'logic.if_bool'}
      {@render checkRow('invert', 'Invert condition (!cond)', false)}
    {:else if node.kind === 'logic.transform'}
      {@render areaField('template', 'template', 'Template with {{vars}}…', true)}
    {:else if node.kind === 'session.handoff'}
      {@render selectRow('harness', 'harness', 'eliv_harness', ['claude', 'agy', 'pi'])}
      {@render textRow('brief', 'brief', 'Handoff brief or wire…')}
    {:else if node.kind === 'action.github_pr'}
      {@render selectRow('operation', 'action', 'github_pr_op', ['approve', 'comment', 'request_changes', 'label'])}
      {@render textRow('body', 'body', 'Review body or wire…')}
      {@render safetyPill()}
    {:else if node.kind === 'action.command'}
      {@render textRow('command', 'cmd', 'Shell command…', true)}
      {@render safetyPill()}
    {:else if node.kind === 'action.http'}
      {@render selectRow('method', 'method', 'http_method', ['GET', 'POST', 'PUT', 'PATCH'])}
      {@render textRow('url', 'url', 'https://…', true)}
      {@render safetyPill()}
    {:else if node.kind === 'gate.approval'}
      {@render textRow('title', 'title', 'Approval summary…')}
      {@render checkRow('allow_edit', 'Allow payload edit', true)}
    {:else if node.kind === 'notify.eliv'}
      {@render textRow('title', 'title', 'Notification title…')}
      {@render textRow('message', 'message', 'Message or {{var}}…')}
    {:else if node.kind === 'primitive.text'}
      {@render areaField('value', 'text', 'Text value…')}
    {:else if node.kind === 'primitive.json'}
      {@render areaField('value', 'json', '{}', true)}
    {:else if node.kind === 'primitive.bool'}
      {@const val = boolVal('value', true)}
      <div class="eliv-wf-w-bool-bar">
        <button
          type="button"
          class="eliv-wf-w-bool-opt"
          data-on={val ? 'true' : undefined}
          disabled={readOnly}
          onpointerdown={stop}
          onclick={() => onConfigChange('value', true)}
        >true</button>
        <button
          type="button"
          class="eliv-wf-w-bool-opt"
          data-on={!val ? 'false' : undefined}
          disabled={readOnly}
          onpointerdown={stop}
          onclick={() => onConfigChange('value', false)}
        >false</button>
      </div>
    {:else if node.kind === 'primitive.number'}
      {@render stepperRow('value', 'value', 1, null, 0)}
    {:else}
      {#each inputs.filter((i) => i.mode === 'widget_or_wire').slice(0, 3) as inp (inp.id)}
        {@render textRow(inp.id, inp.label, '')}
      {/each}
    {/if}
  </div>
{/if}
