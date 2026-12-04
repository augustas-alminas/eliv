<script lang="ts">
  import { Button, Dialog, Icon, Input, Segmented, Select, Switch, Tag, Textarea, type Segment, type SelectOption } from 'veil-ui';
  import {
    findNodeDescriptor,
    findTypeDescriptor,
    resolveNodeInputs,
    type GraphNode,
    type NodeState,
    type WorkflowCatalogSnapshot,
  } from '$core';

  const TABS: readonly Segment[] = [
    { value: 'params', label: 'Parameters' },
    { value: 'info', label: 'Info' },
    { value: 'settings', label: 'Settings' },
  ];

  let {
    node,
    catalog,
    onUpdateNode,
    onClose,
  }: {
    node: GraphNode;
    catalog: WorkflowCatalogSnapshot | null;
    onUpdateNode: (patch: Partial<GraphNode>) => void;
    onClose: () => void;
  } = $props();

  let tab = $state<'params' | 'info' | 'settings'>('params');
  let rawOpen = $state(false);
  let bigEditorField = $state<{ readonly id: string; readonly label: string; readonly isJson: boolean } | null>(null);
  let bigEditorText = $state('');

  const desc = $derived(findNodeDescriptor(catalog, node.kind));
  const inputs = $derived(resolveNodeInputs(node, catalog));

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

  function openBigEditor(id: string, label: string, isJson: boolean): void {
    bigEditorField = { id, label, isJson };
    bigEditorText = isJson ? jsonText(id) : stringVal(id);
  }

  function saveBigEditor(): void {
    if (bigEditorField === null) return;
    if (bigEditorField.isJson) {
      try {
        updateConfig(bigEditorField.id, JSON.parse(bigEditorText));
      } catch {
        return;
      }
    } else {
      updateConfig(bigEditorField.id, bigEditorText);
    }
    bigEditorField = null;
  }
</script>

<aside class="eliv-wf-inspector" aria-label="Node inspector">
  <header class="eliv-wf-inspector-head">
    <div style:min-width="0">
      <div style:font-weight="600">{node.label}</div>
      <Tag face="mono">{node.kind}</Tag>
    </div>
    <div class="eliv-wf-row">
      <Button variant="ghost" size="sm" onclick={() => (rawOpen = true)}>{'{ }'}</Button>
      <Button variant="ghost" size="sm" icon="x" label="Close inspector" onclick={onClose} />
    </div>
  </header>

  <div style:padding="8px 12px 0">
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
      {#each inputs.filter((i) => i.mode !== 'wire_only') as inp (inp.id)}
        <div style:display="flex" style:flex-direction="column" style:gap="4px">
          <div class="eliv-wf-row-between">
            <span style:font-size="12px" style:font-weight="500">
              {#if inp.mode === 'policy_static'}<Icon name="lock" />{/if}
              {inp.label}
            </span>
            {#if inp.widget === 'multiline' || inp.widget === 'json_editor' || inp.widget === 'output_ports' || inp.widget === 'rule_list'}
              <Button
                variant="ghost"
                size="sm"
                icon="external"
                label={`Expand ${inp.label}`}
                onclick={() => openBigEditor(inp.id, inp.label, inp.widget !== 'multiline')}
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
      <p class="eliv-wf-sub">{desc?.description ?? 'Workflow graph node.'}</p>
      {#if desc !== undefined && desc.doc_bullets.length > 0}
        <ul style:margin="0" style:padding-left="16px">
          {#each desc.doc_bullets as b (b)}
            <li class="eliv-wf-sub">{b}</li>
          {/each}
        </ul>
      {/if}
      <div class="eliv-wf-row">
        <Tag face="mono">side effect: {desc?.side_effect_level ?? 'pure'}</Tag>
        <Tag face="mono">id: {node.id}</Tag>
      </div>
    {:else}
      <Input
        label="Node label"
        value={node.label}
        onchange={(val) => onUpdateNode({ label: val })}
      />
      <Select
        label="Execution state"
        value={node.state}
        options={[
          { value: 'normal', label: 'Normal' },
          { value: 'bypass', label: 'Bypass (pass-through)' },
          { value: 'mute', label: 'Mute (halt branch)' },
        ]}
        onchange={(v) => {
          if (v === 'normal' || v === 'bypass' || v === 'mute') onUpdateNode({ state: v as NodeState });
        }}
      />
      <Switch
        label="Pin position on canvas"
        checked={node.pinned}
        onchange={(checked) => onUpdateNode({ pinned: checked })}
      />
    {/if}
  </div>
</aside>

<Dialog bind:open={rawOpen} title={`Node JSON — ${node.id}`}>
  <pre class="eliv-wf-pre">{JSON.stringify(node, null, 2)}</pre>
  {#snippet foot()}
    <Button variant="primary" onclick={() => (rawOpen = false)}>Close</Button>
  {/snippet}
</Dialog>

<Dialog open={bigEditorField !== null} title={bigEditorField?.label ?? 'Edit'} onclose={() => (bigEditorField = null)}>
  <Textarea label={bigEditorField?.label ?? 'Editor'} bind:value={bigEditorText} rows={14} />
  {#snippet foot()}
    <Button variant="secondary" onclick={() => (bigEditorField = null)}>Cancel</Button>
    <Button variant="primary" onclick={saveBigEditor}>Apply</Button>
  {/snippet}
</Dialog>
