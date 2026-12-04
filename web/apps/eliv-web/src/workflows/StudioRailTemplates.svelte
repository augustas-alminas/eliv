<script lang="ts">
  import { Badge, Button, Search, useToaster } from 'veil-ui';
  import { parseGraphJson, useWorkbench, type WorkflowGraph, type WorkflowTemplateRecord } from '$core';

  const store = useWorkbench();
  const toaster = useToaster();
  let query = $state('');
  let busy = $state(false);

  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (q === '') return store.workflows.templates;
    return store.workflows.templates.filter(
      (t) => t.name.toLowerCase().includes(q) || t.description.toLowerCase().includes(q),
    );
  });

  const customTemplates = $derived(filtered.filter((t) => !t.builtin));
  const starterTemplates = $derived(filtered.filter((t) => t.builtin));

  function nodeCountOf(tpl: WorkflowTemplateRecord): number {
    return parseGraphJson(tpl.graph_json)?.nodes.length ?? 0;
  }

  async function createBlank(): Promise<void> {
    busy = true;
    try {
      const name = `Workflow ${String(store.workflows.templates.length + 1)}`;
      const graph: WorkflowGraph = {
        schema_version: 1,
        id: `wf-${String(Date.now())}`,
        name,
        description: 'Custom workflow template',
        groups: [],
        nodes: [
          {
            id: 'trig_1',
            kind: 'trigger.action',
            label: 'Action Input',
            config: { prompt_label: 'Describe task…', agent_callable: false },
            state: 'normal',
            pinned: false,
            collapsed: false,
            ui: { x: 80, y: 160 },
          },
        ],
        edges: [],
      };
      const created = await store.workflows.api.createTemplate({ name, description: graph.description, graph });
      await store.workflows.ensureLoaded(true);
      store.workflows.selectedTemplateId = created.id;
      toaster.show(`Created ${created.name}`);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Create failed');
    } finally {
      busy = false;
    }
  }

  async function duplicateTemplate(tpl: WorkflowTemplateRecord): Promise<void> {
    const parsed = parseGraphJson(tpl.graph_json);
    if (parsed === null) return;
    busy = true;
    try {
      const name = `${tpl.name} (Copy)`;
      const graph: WorkflowGraph = { ...parsed, id: `wf-${String(Date.now())}`, name };
      const created = await store.workflows.api.createTemplate({ name, description: tpl.description, graph });
      await store.workflows.ensureLoaded(true);
      store.workflows.selectedTemplateId = created.id;
      toaster.show(`Duplicated to ${created.name}`);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Duplicate failed');
    } finally {
      busy = false;
    }
  }

  async function deleteTemplate(tpl: WorkflowTemplateRecord): Promise<void> {
    busy = true;
    try {
      await store.workflows.api.deleteTemplate(tpl.id);
      await store.workflows.ensureLoaded(true);
      if (store.workflows.selectedTemplateId === tpl.id) {
        store.workflows.selectedTemplateId = store.workflows.templates[0]?.id ?? null;
      }
      toaster.show(`Deleted ${tpl.name}`);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Delete failed');
    } finally {
      busy = false;
    }
  }
</script>

{#snippet tplRow(tpl: WorkflowTemplateRecord)}
  <div
    class="eliv-wf-tpl-item"
    role="button"
    tabindex="0"
    data-active={store.workflows.selectedTemplateId === tpl.id ? '' : undefined}
    onclick={() => (store.workflows.selectedTemplateId = tpl.id)}
    onkeydown={(e) => {
      if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        store.workflows.selectedTemplateId = tpl.id;
      }
    }}
  >
    <div class="eliv-wf-tpl-copy">
      <span class="eliv-wf-run-title">{tpl.name}</span>
      <span class="eliv-wf-lib-desc">{String(nodeCountOf(tpl))} nodes · {tpl.builtin ? 'starter' : 'custom'}</span>
    </div>
    <div class="eliv-wf-tpl-acts">
      <Button
        variant="ghost"
        size="sm"
        icon="copy"
        label={`Duplicate ${tpl.name}`}
        disabled={busy}
        onclick={(e) => {
          e.stopPropagation();
          void duplicateTemplate(tpl);
        }}
      />
      {#if !tpl.builtin}
        <Button
          variant="ghost"
          size="sm"
          icon="trash"
          label={`Delete ${tpl.name}`}
          disabled={busy}
          onclick={(e) => {
            e.stopPropagation();
            void deleteTemplate(tpl);
          }}
        />
      {/if}
    </div>
  </div>
{/snippet}

<div class="eliv-wf-rail-runs-head">
  <div class="eliv-wf-rail-label">
    <span>Templates</span>
    <Button variant="secondary" size="sm" icon="plus" disabled={busy} onclick={() => void createBlank()}>New</Button>
  </div>
  <Search bind:value={query} label="Filter templates" placeholder="Filter templates…" />
</div>

<div class="eliv-wf-rail-runs">
  {#if filtered.length === 0}
    <p class="eliv-wf-sub" style:padding="8px">No matching templates.</p>
  {:else}
    {#if customTemplates.length > 0}
      <div class="eliv-wf-rail-group">
        <div class="eliv-wf-rail-group-head">
          <span>Custom</span>
          <Badge value={customTemplates.length} />
        </div>
        {#each customTemplates as tpl (tpl.id)}
          {@render tplRow(tpl)}
        {/each}
      </div>
    {/if}

    {#if starterTemplates.length > 0}
      <div class="eliv-wf-rail-group">
        <div class="eliv-wf-rail-group-head">
          <span>Starter templates</span>
          <Badge value={starterTemplates.length} />
        </div>
        {#each starterTemplates as tpl (tpl.id)}
          {@render tplRow(tpl)}
        {/each}
      </div>
    {/if}
  {/if}
</div>
