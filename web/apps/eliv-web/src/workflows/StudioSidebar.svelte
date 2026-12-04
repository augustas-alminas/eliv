<script lang="ts">
  import { Icon } from 'veil-ui';
  import {
    startDragWidth,
    STUDIO_SIDEBAR_DEFAULT_WIDTH,
    STUDIO_SIDEBAR_MAX_WIDTH,
    STUDIO_SIDEBAR_MIN_WIDTH,
    type StudioSidebarPanel,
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
    onToggleOpen,
    onResizeWidth,
    onResizingChange,
    onCreateBlank,
    onInsertNode,
  }: {
    activePanel: StudioSidebarPanel | null;
    width: number;
    loadedTemplateId: string | null;
    dirty: boolean;
    hasActiveGraph: boolean;
    onTogglePanel: (panel: StudioSidebarPanel) => void;
    onToggleOpen: (open: boolean) => void;
    onResizeWidth: (width: number) => void;
    onResizingChange: (active: boolean) => void;
    onCreateBlank: () => Promise<void>;
    onInsertNode: (kind: string) => void;
  } = $props();

  let resizing = $state(false);

  function onResizePointerDown(event: PointerEvent): void {
    if (event.button !== 0) return;
    event.preventDefault();
    resizing = true;
    onResizingChange(true);
    const maxW = Math.max(
      STUDIO_SIDEBAR_MIN_WIDTH,
      Math.min(STUDIO_SIDEBAR_MAX_WIDTH, Math.floor(globalThis.innerWidth * 0.42)),
    );
    startDragWidth(
      event,
      width,
      1,
      { min: STUDIO_SIDEBAR_MIN_WIDTH, max: maxW },
      (nextWidth) => {
        onResizeWidth(nextWidth);
      },
      () => {
        resizing = false;
        onResizingChange(false);
      },
    );
  }
</script>

<div class="eliv-wf-studio-side">
  <nav class="eliv-wf-studio-strip" aria-label="Studio sidebar">
    <button
      type="button"
      class="eliv-wf-strip-btn"
      data-active={activePanel === 'templates' ? '' : undefined}
      aria-pressed={activePanel === 'templates'}
      aria-label="Workflow templates"
      title="Templates"
      onclick={() => onTogglePanel('templates')}
    >
      <Icon name="layers" />
    </button>
    <button
      type="button"
      class="eliv-wf-strip-btn"
      data-active={activePanel === 'nodes' ? '' : undefined}
      aria-pressed={activePanel === 'nodes'}
      aria-label="Node library"
      title="Node library"
      onclick={() => onTogglePanel('nodes')}
    >
      <Icon name="box" />
    </button>

    <div class="eliv-wf-strip-foot">
      <button
        type="button"
        class="eliv-wf-strip-btn"
        aria-label={activePanel !== null ? 'Collapse Studio sidebar' : 'Expand Studio sidebar'}
        title={activePanel !== null ? 'Collapse sidebar' : 'Expand sidebar'}
        onclick={() => onToggleOpen(activePanel === null)}
      >
        <Icon name={activePanel !== null ? 'chevron-left' : 'chevron-right'} />
      </button>
    </div>
  </nav>

  {#if activePanel !== null}
    <aside
      class="eliv-wf-studio-drawer"
      aria-label={activePanel === 'templates' ? 'Workflow templates' : 'Node library'}
      style:width={`${String(width)}px`}
    >
      {#if activePanel === 'templates'}
        <StudioTemplatesPanel {loadedTemplateId} {dirty} {onCreateBlank} onCollapse={() => onToggleOpen(false)} />
      {:else}
        <StudioNodesPanel disabled={!hasActiveGraph} {onInsertNode} onCollapse={() => onToggleOpen(false)} />
      {/if}
    </aside>

    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      class="eliv-wf-insp-handle"
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize Studio sidebar"
      data-resizing={resizing ? '' : undefined}
      onpointerdown={onResizePointerDown}
      ondblclick={() => onResizeWidth(STUDIO_SIDEBAR_DEFAULT_WIDTH)}
    ></div>
  {/if}
</div>
