<script lang="ts">
  import { Button, Dialog, Empty, Notice, Select, Tag, Textarea, useToaster } from 'veil-ui';
  import { resolveNodeOutputs, useWorkbench, type CanvasPoint } from '$core';
  import BigTextModal from './BigTextModal.svelte';
  import NodeBrowserDrawer from './NodeBrowserDrawer.svelte';
  import { StudioControl } from './studio-control.svelte';
  import StudioInspector from './StudioInspector.svelte';
  import WorkflowCanvas from './WorkflowCanvas.svelte';

  const store = useWorkbench();
  const toaster = useToaster();
  const ctrl = new StudioControl();

  let spawnPos = $state<CanvasPoint>({ x: 260, y: 200 });
  let bigEditor = $state<{
    readonly nodeId: string;
    readonly key: string;
    readonly label: string;
    readonly isJson: boolean;
  } | null>(null);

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
  const wireSourceLabel = $derived.by(() => {
    if (activeGraph === null || ctrl.pendingWire === null) return '';
    return activeGraph.nodes.find((n) => n.id === ctrl.pendingWire?.nodeId)?.label ?? ctrl.pendingWire.nodeId;
  });

  const bigEditorValue = $derived.by(() => {
    if (bigEditor === null || activeGraph === null) return '';
    const node = activeGraph.nodes.find((n) => n.id === bigEditor?.nodeId);
    const val = node?.config[bigEditor.key];
    if (val === undefined || val === null) return '';
    return typeof val === 'string' ? val : JSON.stringify(val, null, 2);
  });

  const bigEditorVariables = $derived.by((): readonly string[] => {
    if (activeGraph === null) return [];
    const vars: string[] = [];
    for (const n of activeGraph.nodes) {
      if (n.id === bigEditor?.nodeId) continue;
      for (const out of resolveNodeOutputs(n, store.workflows.catalog)) {
        if (out.type_id !== 'flow' && out.type_id !== 'tool' && out.type_id !== 'skill') {
          vars.push(`${n.id}.${out.id}`);
        }
      }
    }
    for (const s of store.workflows.secrets) {
      vars.push(`secret.${s.name}`);
    }
    return vars.slice(0, 14);
  });

  function applyBigEditor(nextText: string): void {
    if (bigEditor === null || activeGraph === null) return;
    if (bigEditor.isJson) {
      try {
        const parsed: unknown = JSON.parse(nextText);
        ctrl.canvas.updateNodeConfig(activeGraph, bigEditor.nodeId, bigEditor.key, parsed, (g) =>
          ctrl.updateActiveGraph(g),
        );
      } catch {
        toaster.show('Invalid JSON value');
        return;
      }
    } else {
      ctrl.canvas.updateNodeConfig(activeGraph, bigEditor.nodeId, bigEditor.key, nextText, (g) =>
        ctrl.updateActiveGraph(g),
      );
    }
    bigEditor = null;
  }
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
          spawnPos = { x: 260, y: 200 };
          ctrl.browserOpen = true;
        }}
      >
        Add node
      </Button>
      {#if ctrl.dirty}<Tag face="mono">unsaved</Tag>{/if}
    </div>

    <div class="eliv-wf-row">
      <Button
        variant="ghost"
        size="sm"
        icon="arrow-left"
        label="Undo (Ctrl+Z)"
        disabled={!ctrl.canvas.history.canUndo}
        onclick={() => activeGraph && ctrl.canvas.undo(activeGraph, (next) => ctrl.updateActiveGraph(next))}
      />
      <Button
        variant="ghost"
        size="sm"
        icon="arrow-right"
        label="Redo (Ctrl+Shift+Z)"
        disabled={!ctrl.canvas.history.canRedo}
        onclick={() => activeGraph && ctrl.canvas.redo(activeGraph, (next) => ctrl.updateActiveGraph(next))}
      />
      <div class="eliv-wf-bar-sep"></div>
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
      <div class="eliv-wf-bar-sep"></div>
      <Button
        variant={ctrl.inspectorOpen ? 'secondary' : 'ghost'}
        size="sm"
        icon="sliders"
        onclick={() => (ctrl.inspectorOpen = !ctrl.inspectorOpen)}
      >
        Inspector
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
        rootName={ctrl.graph?.name ?? activeGraph.name}
        catalog={store.workflows.catalog}
        ctrl={ctrl.canvas}
        onChange={(next) => ctrl.updateActiveGraph(next)}
        onOpenInfo={() => (ctrl.inspectorOpen = true)}
        onOpenBigEditor={(nodeId, key, label, mono) => {
          bigEditor = { nodeId, key, label, isJson: mono && key !== 'template' };
        }}
        onEnterSubgraph={(subId) => {
          ctrl.canvas.subgraphStack = [...ctrl.canvas.subgraphStack, subId];
          ctrl.canvas.clearSelection();
        }}
        onJumpBreadcrumb={(depth) => {
          ctrl.canvas.subgraphStack = ctrl.canvas.subgraphStack.slice(0, depth);
          ctrl.canvas.clearSelection();
        }}
        onRequestAddNode={(pos) => {
          ctrl.pendingWire = null;
          spawnPos = pos;
          ctrl.browserOpen = true;
        }}
        onDropEmptyWire={(drag) => {
          ctrl.pendingWire = drag;
          spawnPos = drag.cursorWorld;
          ctrl.browserOpen = true;
        }}
      />

      {#if ctrl.inspectorOpen && selectedNode !== null}
        <StudioInspector
          node={selectedNode}
          catalog={store.workflows.catalog}
          onUpdateNode={(patch) => ctrl.updateSelectedNode(patch)}
          onOpenBigEditor={(key, label, isJson) => {
            bigEditor = { nodeId: selectedNode.id, key, label, isJson };
          }}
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
  sourceNodeLabel={wireSourceLabel}
  onPick={(desc) => {
    if (activeGraph === null) return;
    const pos = ctrl.pendingWire?.cursorWorld ?? spawnPos;
    const created = ctrl.canvas.addNode(
      activeGraph,
      desc,
      pos,
      (next) => ctrl.updateActiveGraph(next),
      ctrl.pendingWire,
      store.workflows.catalog,
    );
    ctrl.pendingWire = null;
    ctrl.canvas.selectSingleNode(created.id, false);
    ctrl.inspectorOpen = true;
  }}
/>

<BigTextModal
  open={bigEditor !== null}
  title={bigEditor?.label ?? 'Edit text'}
  subtitle={bigEditor === null ? '' : `${bigEditor.nodeId} · ${bigEditor.key}`}
  value={bigEditorValue}
  variables={bigEditorVariables}
  onApply={applyBigEditor}
  onClose={() => (bigEditor = null)}
/>

<Dialog bind:open={ctrl.importOpen} title="Import workflow JSON">
  <Textarea label="Workflow JSON" bind:value={ctrl.importText} rows={12} placeholder="Paste exported workflow JSON…" />
  {#snippet foot()}
    <Button variant="secondary" onclick={() => (ctrl.importOpen = false)}>Cancel</Button>
    <Button variant="primary" onclick={() => void ctrl.importJson(store, toaster)}>Import</Button>
  {/snippet}
</Dialog>
