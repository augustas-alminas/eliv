<script lang="ts">
  import type { GraphPoint } from 'veil-graph';
  import { ActivityRail, Button, Dialog, Empty, Input, Notice, Textarea, useToaster, type ActivityRailItem } from 'veil-ui';
  import {
    extractPresetPayload,
    findNodeDescriptor,
    resolveNodeOutputs,
    useWorkbench,
    type WorkflowPresetRecord,
  } from '$core';
  import BigTextModal from './BigTextModal.svelte';
  import NodeBrowserDrawer from './NodeBrowserDrawer.svelte';
  import { StudioControl } from './studio-control.svelte';
  import StudioInspector from './StudioInspector.svelte';
  import StudioSidebar from './StudioSidebar.svelte';
  import StudioToolbar from './StudioToolbar.svelte';
  import WorkflowCanvas from './WorkflowCanvas.svelte';

  const INSPECTOR_ITEMS: readonly ActivityRailItem[] = [{ id: 'inspector', label: 'Inspector', icon: 'sliders' }];

  const store = useWorkbench();
  const toaster = useToaster();
  const ctrl = new StudioControl();

  let spawnPos = $state<GraphPoint>({ x: 260, y: 200 });
  let browserAnchor = $state<GraphPoint | null>(null);
  let inspectorWidth = $state(340);
  let bigEditor = $state<{
    readonly nodeId: string;
    readonly key: string;
    readonly label: string;
    readonly isJson: boolean;
  } | null>(null);
  let presetDialogOpen = $state(false);
  let presetName = $state('');
  let presetDesc = $state('');
  let savingPreset = $state(false);

  $effect(() => {
    ctrl.loadTemplate(store, store.workflows.selectedTemplateId);
  });

  const activeGraph = $derived(ctrl.activeGraph);
  const currentTemplate = $derived(
    ctrl.loadedTemplateId === null
      ? null
      : (store.workflows.templates.find((t) => t.id === ctrl.loadedTemplateId) ?? null),
  );
  const selectedNode = $derived(
    activeGraph === null || ctrl.canvas.primaryNodeId === null
      ? null
      : (activeGraph.nodes.find((n) => n.id === ctrl.canvas.primaryNodeId) ?? null),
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

  function insertNodeKind(kind: string): void {
    if (activeGraph === null) return;
    const desc = findNodeDescriptor(store.workflows.catalog, kind);
    if (desc === undefined) return;
    const pos = ctrl.canvas.viewportSpawnPoint(activeGraph);
    const created = ctrl.canvas.addNode(activeGraph, desc, pos, (next) => ctrl.updateActiveGraph(next));
    ctrl.canvas.selectSingleNode(created.id, false);
  }

  function insertPresetAt(preset: WorkflowPresetRecord, pos?: GraphPoint): void {
    if (activeGraph === null) return;
    const target = pos ?? ctrl.canvas.viewportSpawnPoint(activeGraph);
    ctrl.canvas.insertPreset(activeGraph, preset, target, (next) => ctrl.updateActiveGraph(next));
    toaster.show(`Inserted preset "${preset.name}"`);
  }

  function openSavePreset(): void {
    if (activeGraph === null || ctrl.canvas.view.selectedNodes.size === 0) return;
    const first = activeGraph.nodes.find((n) => ctrl.canvas.view.selectedNodes.has(n.id));
    presetName =
      ctrl.canvas.view.selectedNodes.size === 1 && first !== undefined ? `${first.label} preset` : 'Node snippet';
    presetDesc = '';
    presetDialogOpen = true;
  }

  async function confirmSavePreset(): Promise<void> {
    if (activeGraph === null || presetName.trim() === '') return;
    const payload = extractPresetPayload(activeGraph, ctrl.canvas.view.selectedNodes);
    if (payload === null) return;
    savingPreset = true;
    try {
      await store.workflows.savePreset({
        name: presetName.trim(),
        description: presetDesc.trim(),
        nodes: payload.nodes,
        edges: payload.edges,
      });
      presetDialogOpen = false;
      toaster.show(`Saved preset "${presetName.trim()}"`);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Failed to save preset');
    } finally {
      savingPreset = false;
    }
  }

  function renameTemplate(nextName: string): void {
    const clean = nextName.trim();
    if (ctrl.graph === null || clean === '' || clean === ctrl.graph.name) return;
    ctrl.graph = { ...ctrl.graph, name: clean };
  }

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
  <StudioToolbar
    templateName={ctrl.graph?.name ?? null}
    isBuiltin={currentTemplate?.builtin === true}
    hasActiveGraph={activeGraph !== null}
    canUndo={ctrl.canvas.history.canUndo}
    canRedo={ctrl.canvas.history.canRedo}
    saving={ctrl.saving}
    inspectorOpen={ctrl.inspectorOpen}
    diff={ctrl.diff}
    onRename={renameTemplate}
    onQuickAdd={() => {
      if (activeGraph === null) return;
      ctrl.pendingWire = null;
      browserAnchor = null;
      spawnPos = ctrl.canvas.viewportSpawnPoint(activeGraph);
      ctrl.browserOpen = true;
    }}
    onAutoLayout={() => {
      if (activeGraph === null) return;
      ctrl.canvas.autoLayout(activeGraph, store.workflows.catalog, (next) => ctrl.updateActiveGraph(next), false);
    }}
    onUndo={() => activeGraph && ctrl.canvas.undo(activeGraph, (next) => ctrl.updateActiveGraph(next))}
    onRedo={() => activeGraph && ctrl.canvas.redo(activeGraph, (next) => ctrl.updateActiveGraph(next))}
    onValidate={() => void ctrl.validate(store, toaster)}
    onRevert={() => ctrl.revert(toaster)}
    onSave={() => void ctrl.save(store, toaster)}
    onExportJson={() => ctrl.exportJson(toaster)}
    onImportJson={() => (ctrl.importOpen = true)}
    onToggleInspector={() => (ctrl.inspectorOpen = !ctrl.inspectorOpen)}
  />

  {#if ctrl.issues.length > 0}
    <div class="eliv-wf-banner-pad">
      <Notice tone="warn" title={`${String(ctrl.issues.length)} validation issue(s)`}>
        {ctrl.issues[0]?.message}
      </Notice>
    </div>
  {/if}

  {#if ctrl.canvas.statusMessage !== null}
    <div class="eliv-wf-banner-pad">
      <Notice tone="info" title="Canvas notice">{ctrl.canvas.statusMessage}</Notice>
    </div>
  {/if}

  <div class="eliv-wf-studio-body">
    <StudioSidebar
      activePanel={store.workflows.studioSidebarPanel}
      width={store.workflows.studioSidebarWidth}
      loadedTemplateId={ctrl.loadedTemplateId}
      dirty={ctrl.dirty}
      hasActiveGraph={activeGraph !== null}
      onTogglePanel={(panel) => {
        if (panel === null) store.workflows.setStudioSidebarOpen(false);
        else store.workflows.toggleStudioSidebar(panel);
      }}
      onResizeWidth={(w) => store.workflows.setStudioSidebarWidth(w)}
      onCreateBlank={() => ctrl.createBlank(store, toaster)}
      onInsertNode={insertNodeKind}
      onInsertPreset={(preset) => insertPresetAt(preset)}
    />

    {#if activeGraph === null}
      <div class="eliv-wf-scroll">
        <Empty icon="layers" title="No template selected">
          Pick a template or create a new one from the Studio sidebar.
          {#snippet actions()}
            <Button variant="primary" size="sm" icon="plus" onclick={() => void ctrl.createBlank(store, toaster)}>
              New template
            </Button>
          {/snippet}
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
          bigEditor = { nodeId, key, label, isJson: mono && key !== 'template' && key !== 'command' };
        }}
        onEnterSubgraph={(subId) => {
          ctrl.canvas.subgraphStack = [...ctrl.canvas.subgraphStack, subId];
          ctrl.canvas.clearSelection();
        }}
        onJumpBreadcrumb={(depth) => {
          ctrl.canvas.subgraphStack = ctrl.canvas.subgraphStack.slice(0, depth);
          ctrl.canvas.clearSelection();
        }}
        onRequestAddNode={(pos, screen) => {
          ctrl.pendingWire = null;
          spawnPos = pos;
          browserAnchor = screen;
          ctrl.browserOpen = true;
        }}
        onDropNodeKind={(kind, worldPos) => {
          const desc = findNodeDescriptor(store.workflows.catalog, kind);
          if (desc === undefined) return;
          const created = ctrl.canvas.addNode(activeGraph, desc, worldPos, (next) => ctrl.updateActiveGraph(next));
          ctrl.canvas.selectSingleNode(created.id, false);
        }}
        onDropPresetId={(presetId, worldPos) => {
          const preset = store.workflows.presets.find((p) => p.id === presetId);
          if (preset !== undefined) insertPresetAt(preset, worldPos);
        }}
        onSavePreset={openSavePreset}
        onDropEmptyWire={(drag, screen) => {
          ctrl.pendingWire = drag;
          spawnPos = drag.cursorWorld;
          browserAnchor = screen;
          ctrl.browserOpen = true;
        }}
      />

      <ActivityRail
        side="right"
        items={INSPECTOR_ITEMS}
        bind:active={() => (ctrl.inspectorOpen ? 'inspector' : null), (next) => (ctrl.inspectorOpen = next !== null)}
        bind:width={inspectorWidth}
        minWidth={260}
        maxWidth={560}
        label="Node inspector"
        panelTitle={selectedNode?.label ?? 'Inspector'}
      >
        {#snippet children()}
          {#if selectedNode !== null}
            <StudioInspector
              node={selectedNode}
              catalog={store.workflows.catalog}
              onUpdateNode={(patch) => ctrl.updateSelectedNode(patch)}
              onOpenBigEditor={(key, label, isJson) => {
                bigEditor = { nodeId: selectedNode.id, key, label, isJson };
              }}
            />
          {:else}
            <div class="eliv-wf-inspector-body">
              <Empty icon="sliders" title="No node selected" compact>
                Click any node on the canvas to inspect its parameters, documentation, and settings.
              </Empty>
            </div>
          {/if}
        {/snippet}
      </ActivityRail>
    {/if}
  </div>

  <NodeBrowserDrawer
    bind:open={ctrl.browserOpen}
    catalog={store.workflows.catalog}
    connectionFilter={ctrl.pendingWire}
    sourceNodeLabel={wireSourceLabel}
    anchorScreen={browserAnchor}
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
    <Textarea label="Workflow JSON" mono bind:value={ctrl.importText} rows={12} placeholder="Paste exported workflow JSON…" />
    {#snippet foot()}
      <Button variant="secondary" onclick={() => (ctrl.importOpen = false)}>Cancel</Button>
      <Button variant="primary" onclick={() => void ctrl.importJson(store, toaster)}>Import</Button>
    {/snippet}
  </Dialog>

  <Dialog bind:open={presetDialogOpen} title="Save node preset">
    <div class="eliv-wf-col">
      <Input label="Preset name" bind:value={presetName} placeholder="PR Review Agent + Rubric" />
      <Input label="Description (optional)" bind:value={presetDesc} placeholder="Configured agent with wired tools" />
    </div>
    {#snippet foot()}
      <Button variant="secondary" onclick={() => (presetDialogOpen = false)}>Cancel</Button>
      <Button variant="primary" disabled={savingPreset || presetName.trim() === ''} onclick={() => void confirmSavePreset()}>
        {savingPreset ? 'Saving…' : 'Save preset'}
      </Button>
    {/snippet}
  </Dialog>
</div>
