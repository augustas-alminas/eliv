<script lang="ts">
  import { Button, Search, useToaster } from 'veil-ui';
  import { parseGraphJson, useWorkbench, type WorkflowGraph, type WorkflowTemplateRecord } from '$core';
  import type { ContextMenuItem } from './canvas-context-menu';
  import StudioContextMenu from './StudioContextMenu.svelte';

  let {
    loadedTemplateId,
    dirty,
    onCreateBlank,
    onCollapse,
  }: {
    loadedTemplateId: string | null;
    dirty: boolean;
    onCreateBlank: () => Promise<void>;
    onCollapse: () => void;
  } = $props();

  const store = useWorkbench();
  const toaster = useToaster();
  let query = $state('');
  let busy = $state(false);
  let contextMenu = $state<{ readonly x: number; readonly y: number; readonly items: readonly ContextMenuItem[] } | null>(
    null,
  );

  function exportTemplateJson(tpl: WorkflowTemplateRecord): void {
    const parsed = parseGraphJson(tpl.graph_json);
    const text = parsed === null ? tpl.graph_json : JSON.stringify(parsed, null, 2);
    void navigator.clipboard?.writeText(text).then(
      () => toaster.show(`Copied ${tpl.name} JSON`),
      () => toaster.show('Could not access clipboard'),
    );
  }

  function openTemplateMenu(event: MouseEvent, tpl: WorkflowTemplateRecord): void {
    event.preventDefault();
    const items: ContextMenuItem[] = [
      {
        kind: 'action',
        id: 'open-tpl',
        label: 'Open template',
        icon: 'layers',
        run: () => {
          store.workflows.selectedTemplateId = tpl.id;
        },
      },
      {
        kind: 'action',
        id: 'dup-tpl',
        label: 'Duplicate',
        icon: 'copy',
        disabled: busy,
        run: () => void duplicateTemplate(tpl),
      },
      {
        kind: 'action',
        id: 'export-tpl',
        label: 'Copy JSON',
        icon: 'download',
        run: () => exportTemplateJson(tpl),
      },
    ];
    if (!tpl.builtin) {
      items.push(
        { kind: 'sep', id: 'sep-tpl-del' },
        {
          kind: 'action',
          id: 'del-tpl',
          label: 'Delete template',
          icon: 'trash',
          danger: true,
          disabled: busy,
          run: () => void deleteTemplate(tpl),
        },
      );
    }
    contextMenu = { x: event.clientX, y: event.clientY, items };
  }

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

  async function createNew(): Promise<void> {
    busy = true;
    try {
      await onCreateBlank();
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
  {@const isDirtyActive = tpl.id === loadedTemplateId && dirty}
  <div
    class="eliv-wf-tpl-item"
    role="button"
    tabindex="0"
    data-active={store.workflows.selectedTemplateId === tpl.id ? '' : undefined}
    onclick={() => (store.workflows.selectedTemplateId = tpl.id)}
    oncontextmenu={(e) => openTemplateMenu(e, tpl)}
    onkeydown={(e) => {
      if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        store.workflows.selectedTemplateId = tpl.id;
      }
    }}
  >
    <div class="eliv-wf-tpl-copy">
      <span class="eliv-wf-run-title">{tpl.name}</span>
      <span class="eliv-wf-lib-desc">
        {String(nodeCountOf(tpl))} nodes · {tpl.builtin ? 'starter' : 'custom'}{isDirtyActive ? ' · unsaved' : ''}
      </span>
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

<header class="eliv-wf-studio-drawer-head">
  <div class="eliv-wf-studio-drawer-title-wrap">
    <span class="eliv-wf-inspector-title">Templates</span>
    <span class="eliv-wf-count">{String(store.workflows.templates.length)}</span>
  </div>
  <div class="eliv-wf-studio-drawer-actions">
    <Button variant="secondary" size="sm" icon="plus" disabled={busy} onclick={() => void createNew()}>New</Button>
    <Button variant="ghost" size="sm" icon="x" label="Collapse sidebar" onclick={onCollapse} />
  </div>
</header>

<div class="eliv-wf-studio-drawer-search">
  <Search bind:value={query} label="Filter templates" placeholder="Filter templates…" />
</div>

<div class="eliv-wf-studio-drawer-body">
  {#if filtered.length === 0}
    <p class="eliv-wf-sub" style:padding="8px">No matching templates.</p>
  {:else}
    {#if customTemplates.length > 0}
      <div class="eliv-wf-rail-group">
        <div class="eliv-wf-rail-group-head">
          <span>Custom</span>
          <span class="eliv-wf-count">{String(customTemplates.length)}</span>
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
          <span class="eliv-wf-count">{String(starterTemplates.length)}</span>
        </div>
        {#each starterTemplates as tpl (tpl.id)}
          {@render tplRow(tpl)}
        {/each}
      </div>
    {/if}
  {/if}
</div>

{#if contextMenu !== null}
  <StudioContextMenu
    x={contextMenu.x}
    y={contextMenu.y}
    items={contextMenu.items}
    onClose={() => (contextMenu = null)}
  />
{/if}
