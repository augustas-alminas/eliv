<script lang="ts">
  import { Button, ContextMenu, ContextMenuControl, ListItem, Search, useToaster, type MenuEntry } from 'veil-ui';
  import { parseGraphJson, useWorkbench, type WorkflowGraph, type WorkflowTemplateRecord } from '$core';

  let {
    loadedTemplateId,
    dirty,
  }: {
    loadedTemplateId: string | null;
    dirty: boolean;
  } = $props();

  const store = useWorkbench();
  const toaster = useToaster();
  const ctx = new ContextMenuControl();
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

  function exportTemplateJson(tpl: WorkflowTemplateRecord): void {
    const parsed = parseGraphJson(tpl.graph_json);
    const text = parsed === null ? tpl.graph_json : JSON.stringify(parsed, null, 2);
    void navigator.clipboard?.writeText(text).then(
      () => toaster.show(`Copied ${tpl.name} JSON`),
      () => toaster.show('Could not access clipboard'),
    );
  }

  function openTemplateMenu(event: MouseEvent, tpl: WorkflowTemplateRecord): void {
    const entries: MenuEntry[] = [
      { label: 'Open template', icon: 'layers', act: () => (store.workflows.selectedTemplateId = tpl.id) },
      {
        label: 'Duplicate',
        icon: 'copy',
        ...(busy ? { disabled: true as const } : {}),
        act: () => void duplicateTemplate(tpl),
      },
      { label: 'Copy JSON', icon: 'download', act: () => exportTemplateJson(tpl) },
    ];
    if (!tpl.builtin) {
      entries.push('separator', {
        label: 'Delete template',
        icon: 'trash',
        danger: true,
        ...(busy ? { disabled: true as const } : {}),
        act: () => void deleteTemplate(tpl),
      });
    }
    ctx.openEvent(event, entries, 'Template actions');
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
  {@const isDirtyActive = tpl.id === loadedTemplateId && dirty}
  <div class="eliv-wf-tpl-wrap" role="presentation" oncontextmenu={(e) => openTemplateMenu(e, tpl)}>
    <ListItem
      title={tpl.name}
      side={isDirtyActive ? 'Unsaved' : undefined}
      dense
      current={store.workflows.selectedTemplateId === tpl.id}
      onselect={() => (store.workflows.selectedTemplateId = tpl.id)}
    >
      {#snippet meta()}
        <span>{String(nodeCountOf(tpl))} nodes · {tpl.builtin ? 'starter' : 'custom'}</span>
      {/snippet}
      {#snippet actions()}
        <Button
          variant="ghost"
          size="sm"
          icon="copy"
          label={`Duplicate ${tpl.name}`}
          disabled={busy}
          onclick={() => void duplicateTemplate(tpl)}
        />
        {#if !tpl.builtin}
          <Button
            variant="ghost"
            size="sm"
            icon="trash"
            label={`Delete ${tpl.name}`}
            disabled={busy}
            onclick={() => void deleteTemplate(tpl)}
          />
        {/if}
      {/snippet}
    </ListItem>
  </div>
{/snippet}

<div class="eliv-wf-drawer-pane">
  <div class="eliv-wf-drawer-search">
    <Search bind:value={query} quiet label="Filter templates" placeholder="Search" />
  </div>

  <div class="eliv-wf-drawer-scroll">
    {#if filtered.length === 0}
      <p class="eliv-wf-sub eliv-wf-pad-sm">No matching templates.</p>
    {:else}
      {#if customTemplates.length > 0}
        <div class="eliv-wf-rail-group">
          <div class="eliv-wf-rail-group-head">
            <span>Custom</span>
            <span class="eliv-wf-count">{String(customTemplates.length)}</span>
          </div>
          <ul class="eliv-wf-list">
            {#each customTemplates as tpl (tpl.id)}
              {@render tplRow(tpl)}
            {/each}
          </ul>
        </div>
      {/if}

      {#if starterTemplates.length > 0}
        <div class="eliv-wf-rail-group">
          <div class="eliv-wf-rail-group-head">
            <span>Starter templates</span>
            <span class="eliv-wf-count">{String(starterTemplates.length)}</span>
          </div>
          <ul class="eliv-wf-list">
            {#each starterTemplates as tpl (tpl.id)}
              {@render tplRow(tpl)}
            {/each}
          </ul>
        </div>
      {/if}
    {/if}
  </div>
</div>

<ContextMenu control={ctx} />
