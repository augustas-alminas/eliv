<script lang="ts">
  import { GraphField } from 'veil-graph';
  import { Button, Input, NumberInput, Select, Switch, Tag, Textarea, type SelectOption } from 'veil-ui';
  import {
    findTypeDescriptor,
    resolveNodeInputs,
    type GraphEdge,
    type GraphNode,
    type ResolvedInputPort,
    type WorkflowCatalogSnapshot,
  } from '$core';

  let {
    node,
    edges,
    catalog,
    readonly = false,
    onConfigChange,
    onOpenBigEditor,
  }: {
    node: GraphNode;
    edges: readonly GraphEdge[];
    catalog: WorkflowCatalogSnapshot | null;
    readonly?: boolean;
    onConfigChange: (key: string, value: unknown) => void;
    onOpenBigEditor?: ((key: string, label: string, mono: boolean) => void) | undefined;
  } = $props();

  const wiredPorts = $derived(new Set(edges.filter((e) => e.to === node.id).map((e) => e.to_port)));

  const inlineInputs = $derived.by((): readonly ResolvedInputPort[] => {
    const all = resolveNodeInputs(node, catalog);
    const runner = typeof node.config['runner'] === 'string' ? node.config['runner'] : 'direct_api';
    const isPrimitive = node.kind.startsWith('primitive.');
    const filtered: ResolvedInputPort[] = [];

    for (const inp of all) {
      if (inp.mode === 'wire_only' || wiredPorts.has(inp.id)) continue;
      if (inp.widget === null) continue;
      if (inp.widget === 'output_ports') continue;
      if (!isPrimitive && (inp.widget === 'json_editor' || inp.widget === 'key_value' || inp.widget === 'files_list')) {
        continue;
      }
      if (inp.mode === 'policy_static' && inp.id !== 'require_approval' && inp.id !== 'seed_first_run') {
        continue;
      }
      if (node.kind === 'agent') {
        if (runner === 'direct_api' && (inp.id === 'harness' || inp.id === 'profile')) continue;
        if (runner === 'local_pty' && inp.id === 'backend') continue;
        if (inp.id === 'context_mode') continue;
      }
      filtered.push(inp);
      if (filtered.length >= 4) break;
    }
    return filtered;
  });

  function strVal(inp: ResolvedInputPort): string {
    const v = node.config[inp.id];
    if (typeof v === 'string') return v;
    return typeof inp.defaultValue === 'string' ? inp.defaultValue : '';
  }

  function numVal(inp: ResolvedInputPort): number {
    const v = node.config[inp.id];
    if (typeof v === 'number' && Number.isFinite(v)) return v;
    return typeof inp.defaultValue === 'number' ? inp.defaultValue : 0;
  }

  function boolVal(inp: ResolvedInputPort): boolean {
    const v = node.config[inp.id];
    if (typeof v === 'boolean') return v;
    return typeof inp.defaultValue === 'boolean' ? inp.defaultValue : false;
  }

  function optionsFor(inp: ResolvedInputPort): readonly SelectOption[] {
    const opts = findTypeDescriptor(catalog, inp.type_id)?.options ?? [];
    if (opts.length === 0) return [{ value: '', label: '(default)' }];
    if (inp.widget === 'dynamic_enum') {
      return [{ value: '', label: '(default)' }, ...opts.map((o) => ({ value: o.value, label: o.label }))];
    }
    return opts.map((o) => ({ value: o.value, label: o.label }));
  }

  function shortLabel(label: string): string {
    if (label === 'Require approval') return 'Approval';
    if (label === 'Seed baseline first run') return 'Seed 1st';
    if (label === 'Cron expression') return 'Cron';
    if (label === 'Poll interval (s)') return 'Interval';
    return label;
  }

  function jsonPreview(inp: ResolvedInputPort): string {
    const raw = node.config[inp.id];
    if (raw === undefined || raw === null) return '{}';
    return typeof raw === 'string' ? raw : JSON.stringify(raw);
  }
</script>

{#each inlineInputs as inp (inp.id)}
  {#if inp.widget === 'multiline'}
    <GraphField label={shortLabel(inp.label)} stacked>
      <div class="eliv-wf-card-area">
        <Textarea
          size="xs"
          rows={3}
          label={inp.label}
          mono={inp.id === 'command' || inp.id === 'template'}
          value={strVal(inp)}
          disabled={readonly}
          onchange={(val) => onConfigChange(inp.id, val)}
        />
        {#if !readonly && onOpenBigEditor !== undefined}
          <Button
            variant="ghost"
            size="sm"
            icon="external"
            label={`Expand ${inp.label}`}
            onclick={() => onOpenBigEditor(inp.id, inp.label, inp.id === 'command' || inp.id === 'template')}
          />
        {/if}
      </div>
    </GraphField>
  {:else if inp.widget === 'bool_toggle'}
    <GraphField label={shortLabel(inp.label)}>
      <Switch
        size="sm"
        label={inp.label}
        checked={boolVal(inp)}
        disabled={readonly}
        onchange={(checked) => onConfigChange(inp.id, checked)}
      />
    </GraphField>
  {:else if inp.widget === 'number_stepper'}
    <GraphField label={shortLabel(inp.label)}>
      <NumberInput
        size="xs"
        label={inp.label}
        value={numVal(inp)}
        disabled={readonly}
        onchange={(val) => onConfigChange(inp.id, val)}
      />
    </GraphField>
  {:else if inp.widget === 'enum_select' || inp.widget === 'dynamic_enum'}
    <GraphField label={shortLabel(inp.label)}>
      <Select
        size="xs"
        label={inp.label}
        options={optionsFor(inp)}
        value={strVal(inp)}
        disabled={readonly}
        onchange={(val) => onConfigChange(inp.id, val)}
      />
    </GraphField>
  {:else if inp.widget === 'rule_list'}
    {@const rules = Array.isArray(node.config[inp.id]) ? node.config[inp.id] : []}
    <GraphField label="Rules">
      <div class="eliv-wf-card-inline">
        <Tag face="ui">{String((rules as readonly unknown[]).length)} rules</Tag>
        {#if !readonly && onOpenBigEditor !== undefined}
          <Button
            variant="ghost"
            size="sm"
            icon="external"
            label="Edit rules"
            onclick={() => onOpenBigEditor(inp.id, inp.label, true)}
          />
        {/if}
      </div>
    </GraphField>
  {:else if inp.widget === 'json_editor' || inp.widget === 'files_list'}
    <GraphField label={shortLabel(inp.label)}>
      <Input
        size="xs"
        mono
        label={inp.label}
        value={jsonPreview(inp)}
        disabled={readonly}
        onchange={(val) => {
          try {
            onConfigChange(inp.id, JSON.parse(val));
          } catch {
            // Keep editing in inspector or modal for multi-line JSON.
          }
        }}
      />
    </GraphField>
  {:else}
    <GraphField label={shortLabel(inp.label)}>
      <Input
        size="xs"
        mono={inp.id === 'repo' || inp.id === 'cron' || inp.id === 'url' || inp.id === 'key_path'}
        label={inp.label}
        value={strVal(inp)}
        disabled={readonly}
        onchange={(val) => onConfigChange(inp.id, val)}
      />
    </GraphField>
  {/if}
{/each}
