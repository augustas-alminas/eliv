<script lang="ts">
  import { Button, Dialog, Field, Icon, Input, Search, Segmented, Select, Switch, Tag, type Segment, type SelectOption } from 'veil-ui';
  import {
    findNodeDescriptor,
    findTypeDescriptor,
    formatPortDisplayLabel,
    formatPortTypeLabel,
    NODE_COLOR_PALETTE,
    normalizeNodeColorKey,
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
    width = 356,
    onUpdateNode,
    onOpenBigEditor,
    onClose,
  }: {
    node: GraphNode;
    catalog: WorkflowCatalogSnapshot | null;
    width?: number;
    onUpdateNode: (patch: Partial<GraphNode>) => void;
    onOpenBigEditor?: (key: string, label: string, mono: boolean) => void;
    onClose: () => void;
  } = $props();

  let tab = $state<'params' | 'info' | 'settings'>('params');
  let paramQuery = $state('');
  let rawOpen = $state(false);

  const desc = $derived(findNodeDescriptor(catalog, node.kind));
  const inputs = $derived(resolveNodeInputs(node, catalog));
  const outputs = $derived(resolveNodeOutputs(node, catalog));
  const activeColorKey = $derived(normalizeNodeColorKey(node.color));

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

  function numVal(key: string, fallback = 0): string {
    const v = node.config[key];
    return typeof v === 'number' ? String(v) : String(fallback);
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

<aside class="eliv-wf-inspector" aria-label="Node inspector" style:width={`${String(width)}px`}>
  <header class="eliv-wf-inspector-head">
    <div style:min-width="0">
      <div class="eliv-wf-inspector-title">{node.label}</div>
      <Tag face="mono">{node.kind}</Tag>
    </div>
    <div class="eliv-wf-row">
      <Button variant="ghost" size="sm" label="Inspect Node JSON" onclick={() => (rawOpen = true)}>{'{ }'}</Button>
      <Button variant="ghost" size="sm" icon="x" label="Close inspector" onclick={onClose} />
    </div>
  </header>

  <div class="eliv-wf-inspector-tabs">
    <Segmented
      label="Inspector tab"
      value={tab}
      segments={TABS}
      onchange={(v) => {
        if (v === 'params' || v === 'info' || v === 'settings') tab = v;
      }}
    />
  </div>

  <div class="eliv-wf-inspector-body">
    {#if tab === 'params'}
      <Search bind:value={paramQuery} label="Filter parameters" placeholder="Filter parameters…" />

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
              label={inp.label}
              checked={boolVal(inp.id, Boolean(inp.defaultValue))}
              onchange={(checked) => updateConfig(inp.id, checked)}
            />
          {:else if inp.widget === 'number_stepper'}
            <Input
              label={inp.label}
              value={numVal(inp.id, typeof inp.defaultValue === 'number' ? inp.defaultValue : 0)}
              mono
              onchange={(val) => {
                const n = Number(val);
                if (Number.isFinite(n)) updateConfig(inp.id, n);
              }}
            />
          {:else if inp.widget === 'enum_select' || inp.widget === 'dynamic_enum'}
            <Select
              label={inp.label}
              value={stringVal(inp.id, typeof inp.defaultValue === 'string' ? inp.defaultValue : '')}
              options={optionsFor(inp.type_id)}
              onchange={(val) => updateConfig(inp.id, val)}
            />
          {:else if inp.widget === 'multiline'}
            <textarea
              class="vl-textarea"
              aria-label={inp.label}
              value={stringVal(inp.id)}
              rows={4}
              oninput={(e) => updateConfig(inp.id, e.currentTarget.value)}
            ></textarea>
          {:else if inp.widget === 'json_editor' || inp.widget === 'output_ports' || inp.widget === 'rule_list' || inp.widget === 'key_value' || inp.widget === 'files_list'}
            <textarea
              class="vl-textarea"
              data-mono=""
              aria-label={inp.label}
              value={jsonText(inp.id)}
              rows={4}
              onchange={(e) => {
                try {
                  updateConfig(inp.id, JSON.parse(e.currentTarget.value));
                } catch {
                  // Keep editing until valid JSON.
                }
              }}
            ></textarea>
          {:else}
            <Input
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
          <Input {wiring} value={node.label} onchange={(val) => onUpdateNode({ label: val })} />
        {/snippet}
      </Field>

      <div class="eliv-wf-insp-field">
        <span class="eliv-wf-insp-sec">Execution state</span>
        <Segmented
          label="Execution state"
          value={node.state}
          segments={STATE_SEGMENTS}
          onchange={(v) => {
            if (v === 'normal' || v === 'bypass' || v === 'mute') onUpdateNode({ state: v as NodeState });
          }}
        />
      </div>

      <div class="eliv-wf-insp-card">
        <span class="eliv-wf-insp-sec">Node color</span>
        <div class="eliv-wf-color-grid">
          {#each NODE_COLOR_PALETTE as item (item.id ?? 'default')}
            <button
              type="button"
              class="eliv-wf-swatch"
              data-active={activeColorKey === item.id ? '' : undefined}
              title={item.label}
              aria-label={item.label}
              onclick={() => onUpdateNode({ color: item.id })}
            >
              <span class="eliv-wf-swatch-dot" style:background={item.swatch}></span>
            </button>
          {/each}
        </div>
      </div>

      <div class="eliv-wf-insp-card">
        <Switch
          label="Pin position on canvas"
          checked={node.pinned}
          onchange={(checked) => onUpdateNode({ pinned: checked })}
        />
      </div>
    {/if}
  </div>
  <Dialog bind:open={rawOpen} title={`Node JSON — ${node.id}`}>
    <pre class="eliv-wf-pre">{JSON.stringify(node, null, 2)}</pre>
    {#snippet foot()}
      <Button variant="primary" onclick={() => (rawOpen = false)}>Close</Button>
    {/snippet}
  </Dialog>
</aside>
