<script lang="ts">
  import type { GraphPoint } from 'veil-graph';
  import { ActivityRail, Button, Dialog, Empty, Notice, Textarea, useToaster, type ActivityRailItem } from 'veil-ui';
  import { findNodeDescriptor, resolveNodeOutputs, useWorkbench } from '$core';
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
</div>
