<script lang="ts">
  import { Button, Dialog, Empty, Notice, Select, Tag, Textarea, useToaster } from 'veil-ui';
  import { useWorkbench } from '$core';
  import NodeBrowserDrawer from './NodeBrowserDrawer.svelte';
  import { StudioControl } from './studio-control.svelte';
  import StudioInspector from './StudioInspector.svelte';
  import WorkflowCanvas from './WorkflowCanvas.svelte';

  const store = useWorkbench();
  const toaster = useToaster();
  const ctrl = new StudioControl();

  $effect(() => {
    ctrl.loadTemplate(store, store.workflows.selectedTemplateId);
  });

  const activeGraph = $derived(ctrl.activeGraph);
  const selectedNode = $derived(
    activeGraph === null || ctrl.canvas.primaryNodeId === null
      ? null
      : (activeGraph.nodes.find((n) => n.id === ctrl.canvas.primaryNodeId) ?? null),
  );
  const templateOptions = $derived(
    store.workflows.templates.map((t) => ({
      value: t.id,
      label: t.builtin ? `${t.name} (Starter)` : t.name,
    })),
  );
</script>

<div class="eliv-wf-stage">
  <header class="eliv-wf-studio-bar">
    <div class="eliv-wf-row">
      {#if templateOptions.length > 0}
        <Select
          label="Template"
          value={ctrl.loadedTemplateId ?? ''}
          options={templateOptions}
          fit
          onchange={(id) => {
            store.workflows.selectedTemplateId = id;
            ctrl.loadedTemplateId = null;
            ctrl.loadTemplate(store, id);
          }}
        />
      {/if}
      <Button variant="secondary" size="sm" icon="plus" onclick={() => void ctrl.createBlank(store, toaster)}>
        New
      </Button>
      <Button
        variant="secondary"
        size="sm"
        icon="plus"
        onclick={() => {
          ctrl.pendingWire = null;
          ctrl.browserOpen = true;
        }}
      >
        Add node
      </Button>
      {#if ctrl.canvas.subgraphStack.length > 0}
        <Button
          variant="ghost"
          size="sm"
          icon="arrow-left"
          onclick={() => (ctrl.canvas.subgraphStack = ctrl.canvas.subgraphStack.slice(0, -1))}
        >
          Exit subgraph ({String(ctrl.canvas.subgraphStack.length)})
        </Button>
      {/if}
      {#if ctrl.dirty}<Tag face="mono">unsaved</Tag>{/if}
    </div>

    <div class="eliv-wf-row">
      <Button variant="ghost" size="sm" icon="copy" label="Export JSON" onclick={() => ctrl.exportJson(toaster)} />
      <Button variant="ghost" size="sm" icon="upload" label="Import JSON" onclick={() => (ctrl.importOpen = true)} />
      <Button variant="secondary" size="sm" icon="check" onclick={() => void ctrl.validate(store, toaster)}>
        Validate
      </Button>
      <Button variant="secondary" size="sm" icon="play" disabled={ctrl.running} onclick={() => void ctrl.dryRun(store, toaster)}>
        Dry run
      </Button>
      <Button variant="primary" size="sm" disabled={ctrl.saving || !ctrl.dirty} onclick={() => void ctrl.save(store, toaster)}>
        {ctrl.saving ? 'Saving…' : 'Save'}
      </Button>
    </div>
  </header>

  {#if ctrl.issues.length > 0}
    <div style:padding="8px 12px">
      <Notice tone="warn" title={`${String(ctrl.issues.length)} validation issue(s)`}>
        {ctrl.issues[0]?.message}
      </Notice>
    </div>
  {/if}

  {#if ctrl.canvas.statusMessage !== null}
    <div style:padding="6px 12px">
      <Notice tone="info" title="Canvas notice">{ctrl.canvas.statusMessage}</Notice>
    </div>
  {/if}

  <div class="eliv-wf-studio-body">
    {#if activeGraph === null}
      <div class="eliv-wf-scroll">
        <Empty icon="layers" title="No template loaded">
          Create a new template or select a starter template above.
        </Empty>
      </div>
    {:else}
      <WorkflowCanvas
        graph={activeGraph}
        catalog={store.workflows.catalog}
        ctrl={ctrl.canvas}
        onChange={(next) => ctrl.updateActiveGraph(next)}
        onOpenInfo={() => (ctrl.inspectorOpen = true)}
        onEnterSubgraph={(subId) => {
          ctrl.canvas.subgraphStack = [...ctrl.canvas.subgraphStack, subId];
          ctrl.canvas.clearSelection();
        }}
        onDropEmptyWire={(drag) => {
          ctrl.pendingWire = drag;
          ctrl.browserOpen = true;
        }}
      />

      {#if ctrl.inspectorOpen && selectedNode !== null}
        <StudioInspector
          node={selectedNode}
          catalog={store.workflows.catalog}
          onUpdateNode={(patch) => ctrl.updateSelectedNode(patch)}
          onClose={() => (ctrl.inspectorOpen = false)}
        />
      {/if}
    {/if}
  </div>
</div>

<NodeBrowserDrawer
  bind:open={ctrl.browserOpen}
  catalog={store.workflows.catalog}
  connectionFilter={ctrl.pendingWire}
  onPick={(desc) => {
    if (activeGraph === null) return;
    const pos = ctrl.pendingWire?.cursorWorld ?? { x: 260, y: 200 };
    const created = ctrl.canvas.addNode(activeGraph, desc, pos, (next) => ctrl.updateActiveGraph(next));
    ctrl.pendingWire = null;
    ctrl.canvas.selectSingleNode(created.id, false);
    ctrl.inspectorOpen = true;
  }}
/>

<Dialog bind:open={ctrl.importOpen} title="Import workflow JSON">
  <Textarea label="Workflow JSON" bind:value={ctrl.importText} rows={12} placeholder="Paste exported workflow JSON…" />
  {#snippet foot()}
    <Button variant="secondary" onclick={() => (ctrl.importOpen = false)}>Cancel</Button>
    <Button variant="primary" onclick={() => void ctrl.importJson(store, toaster)}>Import</Button>
  {/snippet}
</Dialog>
