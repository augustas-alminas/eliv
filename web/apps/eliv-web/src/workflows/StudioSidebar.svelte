<script lang="ts">
  import { ActivityRail, Button, type ActivityRailItem } from 'veil-ui';
  import {
    activeCatalogNodes,
    STUDIO_SIDEBAR_MAX_WIDTH,
    STUDIO_SIDEBAR_MIN_WIDTH,
    useWorkbench,
    type StudioSidebarPanel,
    type WorkflowPresetRecord,
  } from '$core';
  import StudioNodesPanel from './StudioNodesPanel.svelte';
  import StudioTemplatesPanel from './StudioTemplatesPanel.svelte';

  let {
    activePanel,
    width,
    loadedTemplateId,
    dirty,
    hasActiveGraph,
    onTogglePanel,
    onResizeWidth,
    onCreateBlank,
    onInsertNode,
    onInsertPreset,
  }: {
    activePanel: StudioSidebarPanel | null;
    width: number;
    loadedTemplateId: string | null;
    dirty: boolean;
    hasActiveGraph: boolean;
    onTogglePanel: (panel: StudioSidebarPanel | null) => void;
    onResizeWidth: (width: number) => void;
    onCreateBlank: () => Promise<void>;
    onInsertNode: (kind: string) => void;
    onInsertPreset: (preset: WorkflowPresetRecord) => void;
  } = $props();

  const store = useWorkbench();
  let busyNew = $state(false);

  const items = $derived<readonly ActivityRailItem[]>([
    { id: 'templates', label: 'Templates', icon: 'layers', badge: store.workflows.templates.length },
    { id: 'nodes', label: 'Nodes', icon: 'box' },
  ]);

  const panelCount = $derived(
    activePanel === 'templates'
      ? store.workflows.templates.length
      : activePanel === 'nodes'
        ? activeCatalogNodes(store.workflows.catalog).length
        : undefined,
  );

  async function createNew(): Promise<void> {
    busyNew = true;
    try {
      await onCreateBlank();
    } finally {
      busyNew = false;
    }
  }
</script>

<ActivityRail
  side="left"
  {items}
  bind:active={
    () => activePanel,
    (next) => {
      if (next === 'templates' || next === 'nodes' || next === null) onTogglePanel(next);
    }
  }
  bind:width={() => width, (nextW) => onResizeWidth(nextW)}
  minWidth={STUDIO_SIDEBAR_MIN_WIDTH}
  maxWidth={STUDIO_SIDEBAR_MAX_WIDTH}
  label="Studio tools"
  {panelCount}
>
  {#snippet headerActions()}
    {#if activePanel === 'templates'}
      <Button variant="secondary" size="sm" icon="plus" disabled={busyNew} onclick={() => void createNew()}>New</Button>
    {/if}
  {/snippet}

  {#snippet children(panelId)}
    {#if panelId === 'templates'}
      <StudioTemplatesPanel {loadedTemplateId} {dirty} />
    {:else}
      <StudioNodesPanel disabled={!hasActiveGraph} {onInsertNode} {onInsertPreset} />
    {/if}
  {/snippet}
</ActivityRail>
