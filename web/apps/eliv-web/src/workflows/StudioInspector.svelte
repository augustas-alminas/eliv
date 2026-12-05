<script lang="ts">
  import { GRAPH_TONES, toneDotVar, type GraphTone } from 'veil-graph';
  import {
    Button,
    Dialog,
    Field,
    Icon,
    Input,
    NumberInput,
    Search,
    Segmented,
    Select,
    Switch,
    Tag,
    Textarea,
    type Segment,
    type SelectOption,
  } from 'veil-ui';
  import {
    areaLabelOf,
    colorToGraphTone,
    findNodeDescriptor,
    findTypeDescriptor,
    formatPortDisplayLabel,
    formatPortTypeLabel,
    graphToneToColor,
    resolveNodeInputs,
    resolveNodeOutputs,
    type GraphNode,
    type NodeState,
    type WorkflowCatalogSnapshot,
  } from '$core';
  import InlineCodeText from './InlineCodeText.svelte';

  const TABS: readonly Segment[] = [
    { value: 'params', label: 'Parameters' },
    { value: 'info', label: 'Info' },
    { value: 'settings', label: 'Settings' },
  ];

  const STATE_SEGMENTS: readonly Segment[] = [
    { value: 'normal', label: 'Normal' },
    { value: 'bypass', label: 'Bypass' },
    { value: 'mute', label: 'Mute' },
  ];

  let {
    node,
    catalog,
    onUpdateNode,
    onOpenBigEditor,
  }: {
    node: GraphNode;
    catalog: WorkflowCatalogSnapshot | null;
    onUpdateNode: (patch: Partial<GraphNode>) => void;
    onOpenBigEditor?: (key: string, label: string, mono: boolean) => void;
  } = $props();

  let tab = $state<'params' | 'info' | 'settings'>('params');
  let paramQuery = $state('');
  let rawOpen = $state(false);

  const desc = $derived(findNodeDescriptor(catalog, node.kind));
  const inputs = $derived(resolveNodeInputs(node, catalog));
  const outputs = $derived(resolveNodeOutputs(node, catalog));
  const activeTone = $derived<GraphTone>(colorToGraphTone(node.color));

  const editableInputs = $derived.by(() => {
    const q = paramQuery.trim().toLowerCase();
    return inputs.filter((i) => {
      if (i.mode === 'wire_only') return false;
      if (q === '') return true;
      return i.label.toLowerCase().includes(q) || i.id.toLowerCase().includes(q) || i.doc.toLowerCase().includes(q);
    });
  });

  function updateConfig(key: string, value: unknown): void {
    onUpdateNode({ config: { ...node.config, [key]: value } });
  }

  function stringVal(key: string, fallback = ''): string {
    const v = node.config[key];
    return typeof v === 'string' ? v : fallback;
  }

  function boolVal(key: string, fallback = false): boolean {
    const v = node.config[key];
    return typeof v === 'boolean' ? v : fallback;
  }

  function numVal(key: string, fallback = 0): number {
    const v = node.config[key];
    return typeof v === 'number' && Number.isFinite(v) ? v : fallback;
  }

  function jsonText(key: string): string {
    const v = node.config[key];
    if (v === undefined) return '';
    return typeof v === 'string' ? v : JSON.stringify(v, null, 2);
  }

  function optionsFor(typeId: string): readonly SelectOption[] {
    const td = findTypeDescriptor(catalog, typeId);
    const opts = td?.options ?? [];
    return [{ value: '', label: '(default)' }, ...opts.map((o) => ({ value: o.value, label: o.label }))];
  }
</script>

<div class="eliv-wf-drawer-pane">
  <div class="eliv-wf-insp-meta-head">
    <div class="eliv-wf-row">
      <Tag face="mono">{node.kind}</Tag>
      {#if desc !== undefined}<Tag face="ui">{areaLabelOf(desc)}</Tag>{/if}
    </div>
    <Button variant="ghost" size="sm" label="Inspect Node JSON" onclick={() => (rawOpen = true)}>{'{ }'}</Button>
  </div>

  <div class="eliv-wf-drawer-pivot">
    <Segmented
      label="Inspector tab"
      size="sm"
      full
      value={tab}
      segments={TABS}
      onchange={(v) => {
        if (v === 'params' || v === 'info' || v === 'settings') tab = v;
      }}
    />
  </div>

  <div class="eliv-wf-inspector-body">
    {#if tab === 'params'}
      <Search bind:value={paramQuery} quiet label="Filter parameters" placeholder="Filter parameters" />

      {#each editableInputs as inp (inp.id)}
        <div class="eliv-wf-insp-field">
          <div class="eliv-wf-insp-lbl">
            <span class="eliv-wf-insp-lbl-lead">
              {#if inp.mode === 'policy_static'}<Icon name="lock" />{/if}
              <span>{inp.label}</span>
            </span>
            {#if (inp.widget === 'multiline' || inp.widget === 'json_editor' || inp.widget === 'output_ports' || inp.widget === 'rule_list') && onOpenBigEditor !== undefined}
              <Button
                variant="ghost"
                size="sm"
                icon="external"
                label={`Expand ${inp.label}`}
                onclick={() => onOpenBigEditor(inp.id, inp.label, inp.widget !== 'multiline')}
              />
            {/if}
          </div>

          {#if inp.widget === 'bool_toggle'}
            <Switch
              size="sm"
              label={inp.label}
              checked={boolVal(inp.id, Boolean(inp.defaultValue))}
              onchange={(checked) => updateConfig(inp.id, checked)}
            />
          {:else if inp.widget === 'number_stepper'}
            <NumberInput
              size="sm"
              full
              label={inp.label}
              value={numVal(inp.id, typeof inp.defaultValue === 'number' ? inp.defaultValue : 0)}
              onchange={(val) => updateConfig(inp.id, val)}
            />
          {:else if inp.widget === 'enum_select' || inp.widget === 'dynamic_enum'}
            <Select
              size="sm"
              label={inp.label}
              value={stringVal(inp.id, typeof inp.defaultValue === 'string' ? inp.defaultValue : '')}
              options={optionsFor(inp.type_id)}
              onchange={(val) => updateConfig(inp.id, val)}
            />
          {:else if inp.widget === 'multiline'}
            <Textarea
              size="sm"
              rows={4}
              label={inp.label}
              value={stringVal(inp.id)}
              oninput={(val) => updateConfig(inp.id, val)}
            />
          {:else if inp.widget === 'json_editor' || inp.widget === 'output_ports' || inp.widget === 'rule_list' || inp.widget === 'key_value' || inp.widget === 'files_list'}
            <Textarea
              size="sm"
              mono
              rows={4}
              label={inp.label}
              value={jsonText(inp.id)}
              onchange={(val) => {
                try {
                  updateConfig(inp.id, JSON.parse(val));
                } catch {
                  // Keep editing until valid JSON.
                }
              }}
            />
          {:else}
            <Input
              size="sm"
              label={inp.label}
              value={stringVal(inp.id)}
              onchange={(val) => updateConfig(inp.id, val)}
            />
          {/if}
        </div>
      {/each}
    {:else if tab === 'info'}
      <p class="eliv-wf-prev-desc">
        <InlineCodeText text={desc?.description ?? 'Workflow graph node.'} />
      </p>
      {#if desc !== undefined && desc.doc_bullets.length > 0}
        <ul class="eliv-wf-prev-notes">
          {#each desc.doc_bullets as b (b)}
            <li><InlineCodeText text={b} /></li>
          {/each}
        </ul>
      {/if}
      <div class="eliv-wf-row">
        <Tag face="mono">side effect: {desc?.side_effect_level ?? 'pure'}</Tag>
        <Tag face="mono">id: {node.id}</Tag>
      </div>

      {#if inputs.length > 0}
        <div class="eliv-wf-insp-sec">Inputs</div>
        <table class="eliv-wf-doc-table">
          <thead>
            <tr>
              <th>Port</th>
              <th>Type</th>
              <th>Description</th>
            </tr>
          </thead>
          <tbody>
            {#each inputs as inp (inp.id)}
              <tr>
                <td><span class="eliv-wf-doc-param">{formatPortDisplayLabel(inp, 'input')}</span></td>
                <td><span class="eliv-wf-doc-type">{formatPortTypeLabel(inp.type_id)}</span></td>
                <td><InlineCodeText text={inp.doc} /></td>
              </tr>
            {/each}
          </tbody>
        </table>
      {/if}

      {#if outputs.length > 0}
        <div class="eliv-wf-insp-sec">Outputs</div>
        <table class="eliv-wf-doc-table">
          <thead>
            <tr>
              <th>Port</th>
              <th>Type</th>
              <th>Description</th>
            </tr>
          </thead>
          <tbody>
            {#each outputs as out (out.id)}
              <tr>
                <td><span class="eliv-wf-doc-param">{formatPortDisplayLabel(out, 'output')}</span></td>
                <td><span class="eliv-wf-doc-type">{formatPortTypeLabel(out.type_id)}</span></td>
                <td><InlineCodeText text={out.doc} /></td>
              </tr>
            {/each}
          </tbody>
        </table>
      {/if}
    {:else}
      <Field label="Node label">
        {#snippet children(wiring)}
          <Input {wiring} size="sm" value={node.label} onchange={(val) => onUpdateNode({ label: val })} />
        {/snippet}
      </Field>

      <div class="eliv-wf-insp-field">
        <span class="eliv-wf-insp-sec">Execution state</span>
        <Segmented
          label="Execution state"
          size="sm"
          full
          value={node.state}
          segments={STATE_SEGMENTS}
          onchange={(v) => {
            if (v === 'normal' || v === 'bypass' || v === 'mute') onUpdateNode({ state: v as NodeState });
          }}
        />
      </div>

      <div class="eliv-wf-insp-field">
        <span class="eliv-wf-insp-sec">Node tone</span>
        <div class="eliv-wf-color-grid">
          {#each GRAPH_TONES as tone (tone)}
            <button
              type="button"
              class="eliv-wf-swatch"
              data-active={activeTone === tone ? '' : undefined}
              title={tone}
              aria-label={`Set tone ${tone}`}
              onclick={() => onUpdateNode({ color: graphToneToColor(tone) })}
            >
              <span class="eliv-wf-swatch-dot" style:background={toneDotVar(tone)}></span>
            </button>
          {/each}
        </div>
      </div>

      <div class="eliv-wf-insp-row">
        <span class="eliv-wf-insp-sec">Pin position</span>
        <Switch
          size="sm"
          label="Pin position on canvas"
          checked={node.pinned}
          onchange={(checked) => onUpdateNode({ pinned: checked })}
        />
      </div>
    {/if}
  </div>
</div>

<Dialog bind:open={rawOpen} title={`Node JSON — ${node.id}`}>
  <pre class="eliv-wf-pre">{JSON.stringify(node, null, 2)}</pre>
  {#snippet foot()}
    <Button variant="primary" onclick={() => (rawOpen = false)}>Close</Button>
  {/snippet}
</Dialog>
