<script lang="ts">
  import { untrack, type Snippet } from 'svelte';
  import { Button, CopyButton, Icon, Notice, useToaster } from 'veil-ui';
  import { formatPathBreadcrumb, PathText, useWorkbench, type TerminalWorkspaceTab } from '$core';
  import CodePreview from './CodePreview.svelte';
  import DiffPreview from './DiffPreview.svelte';
  import FilesExplorerPane from './FilesExplorerPane.svelte';
  import HtmlPreview from './HtmlPreview.svelte';
  import ImagePreview from './ImagePreview.svelte';
  import MarkdownPreview from './MarkdownPreview.svelte';
  import { formatBytes, PreviewControl } from './preview-control.svelte';
  import PreviewHeader from './PreviewHeader.svelte';
  import './preview-pane.css';

  let { terminalTab }: { terminalTab?: Snippet<[string, boolean, string]> } = $props();

  const store = useWorkbench();
  const toaster = useToaster();
  const control = new PreviewControl();

  const session = $derived(store.selectedSession);
  const project = $derived(session === undefined ? undefined : store.projectById.get(session.project_id));
  const activeTab = $derived(store.activeTab);
  const terminalTabs = $derived(
    store.openTabs.filter((tab): tab is TerminalWorkspaceTab => tab.kind === 'terminal'),
  );
  const activeTerminalTab = $derived(activeTab?.kind === 'terminal' ? activeTab : null);
  const activeFileTab = $derived(activeTab?.kind === 'file' ? activeTab : null);
  const activeFile = $derived(activeFileTab?.path ?? null);
  const activeLine = $derived(activeFileTab?.line ?? null);
  const activeBaseFile = $derived(activeFileTab?.baseFile ?? null);
  const activeRev = $derived(store.previewRevisionFor(activeFile));
  const sessionId = $derived(session?.id);
  const hasFileTab = $derived(activeFileTab !== null);
  const isVisible = $derived(store.workbenchLayout.previewMode !== 'closed');
  const canToggleSource = $derived(control.file?.kind === 'html' || control.file?.kind === 'markdown');

  // Matches the container query in preview-pane.css that turns the docked tree into an overlay.
  const TREE_OVERLAY_MAX_WIDTH = 540;
  let workspaceWidth = $state(0);
  const treeOverlaysFile = $derived(workspaceWidth > 0 && workspaceWidth <= TREE_OVERLAY_MAX_WIDTH);
  const activeTabKey = $derived(
    activeTab === null ? null : `${activeTab.id}|${activeTab.kind === 'file' ? activeTab.path : ''}`,
  );
  let shownTabKey: string | null = null;

  // As an overlay the tree covers what it opens, so showing a tab (a file picked from it, a link, a side
  // terminal) closes it. Docked beside the file it stays put.
  $effect(() => {
    const key = activeTabKey;
    const overlay = treeOverlaysFile;
    untrack(() => {
      if (key !== null && key !== shownTabKey && overlay && store.fileTreeOpen) store.toggleFileTree();
      shownTabKey = key;
    });
  });
  const isShowingCode = $derived(
    control.file !== null && (control.file.kind === 'code' || (canToggleSource && control.showSource)),
  );
  const codeLineCount = $derived.by(() => {
    if (!isShowingCode || control.file?.content === null || control.file?.content === undefined) return 0;
    return control.file.content.split(/\r?\n/u).length;
  });
  const breadcrumb = $derived(
    activeFile === null ? [] : formatPathBreadcrumb(control.file?.rel_path ?? control.file?.path ?? activeFile),
  );
  const breadcrumbParents = $derived(breadcrumb.length > 1 ? breadcrumb.slice(0, -1).join(' › ') : null);
  const breadcrumbLeaf = $derived(breadcrumb.at(-1) ?? '');

  let livePulse = $state(false);
  let lastLoadedKey = '';

  $effect(() => {
    const ts = control.reloadedAt;
    if (ts === 0) return;
    livePulse = true;
    const timer = setTimeout(() => {
      livePulse = false;
    }, 1600);
    return () => clearTimeout(timer);
  });

  $effect(() => {
    const visible = isVisible && hasFileTab;
    const path = activeFile;
    const sid = sessionId;
    const rev = activeRev;
    const baseFile = activeBaseFile;

    if (!visible || path === null) {
      if (path === null) {
        lastLoadedKey = '';
        control.clear();
      }
      return;
    }

    const loadKey = `${sid ?? ''}|${path}`;
    const isReload = lastLoadedKey === loadKey && rev > 0;
    lastLoadedKey = loadKey;
    untrack(() => {
      void control.load(store, path, sid, isReload, baseFile);
    });
  });

  $effect(() => {
    const visible = isVisible && activeFileTab !== null && activeFile !== null;
    store.setPreviewWatch(visible ? [activeFile] : [], session?.id);
  });

  $effect(() => () => {
    store.setPreviewWatch([]);
  });

  function openSessionFile(path: string, line: number | null = null, baseFile?: string, preview = false): void {
    store.openPreviewFile(path, {
      line,
      ...(baseFile === undefined ? {} : { baseFile }),
      ...(preview ? { preview: true } : {}),
    });
  }

  function refreshCurrent(): void {
    if (activeFile === null) return;
    void control.load(store, activeFile, session?.id, true, activeBaseFile);
  }

  async function revealPath(path: string): Promise<void> {
    try {
      await store.api.revealInExplorer({
        path,
        ...(session === undefined ? {} : { session_id: session.id }),
      });
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Failed to reveal in Explorer');
    }
  }
</script>

<aside class="eliv-preview" aria-label="Panel">
  <PreviewHeader />

  {#if session === undefined}
    <div class="eliv-pv-state">No session selected</div>
  {:else}
    <div class="eliv-pv-workspace" bind:clientWidth={workspaceWidth}>
      {#if store.fileTreeOpen}
        <div class="eliv-pv-dock-tree" data-solo={activeTab === null ? '' : undefined}>
          <FilesExplorerPane
            projectId={session.project_id}
            projectName={project?.name ?? 'workspace'}
            sessionId={session.id}
            onOpenFile={(path, pin) => openSessionFile(path, null, undefined, pin !== true)}
          />
        </div>
      {/if}

      {#if activeTab !== null || !store.fileTreeOpen}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="eliv-pv-main"
          onpointerdown={() => store.pinPreviewTab()}
          onwheel={() => store.pinPreviewTab()}
        >
          {#if activeTab === null}
            <div class="eliv-pv-empty-stage">
              <p class="eliv-pv-empty-copy">Open a file from the project tree, or pick an output or diff from Activity.</p>
              <Button variant="secondary" size="sm" icon="folder" onclick={() => store.toggleFileTree()}>
                Show file tree
              </Button>
            </div>
          {:else if activeTab.kind === 'diff'}
            <DiffPreview tab={activeTab} sessionId={session.id} onOpenFile={(path) => openSessionFile(path)} />
          {:else if activeTab.kind === 'file'}
            <div class="eliv-pv-filebar">
              <div class="eliv-pv-crumb-wrap" title={control.file?.path ?? activeFile ?? ''}>
                <span class="eliv-pv-live-dot" data-pulse={livePulse ? '' : undefined} title="Watching for disk changes"></span>
                <div class="eliv-pv-crumb">
                  {#if breadcrumbParents !== null}
                    <span class="eliv-pv-crumb-dir">{breadcrumbParents}</span>
                    <span class="eliv-pv-crumb-sep" aria-hidden="true">›</span>
                  {/if}
                  <span class="eliv-pv-crumb-leaf">{breadcrumbLeaf}</span>
                </div>
                {#if activeLine !== null}
                  <span class="eliv-pv-meta-line">:{activeLine}</span>
                {/if}
                {#if livePulse}
                  <span class="eliv-pv-updated">Updated</span>
                {/if}
                {#if control.file?.kind === 'image' && control.imageDims !== null}
                  <span class="eliv-pv-meta"
                    >{control.imageDims.w}×{control.imageDims.h} · {formatBytes(control.file.size)}</span
                  >
                {:else if isShowingCode && codeLineCount > 0}
                  <span class="eliv-pv-meta">{codeLineCount} lines</span>
                {/if}
              </div>

              <div class="eliv-pv-filebar-acts">
                {#if isShowingCode}
                  <Button
                    variant={control.codeWrap ? 'secondary' : 'ghost'}
                    size="sm"
                    onclick={() => control.toggleCodeWrap()}
                  >
                    Wrap
                  </Button>
                {/if}
                {#if canToggleSource}
                  <button
                    type="button"
                    class="eliv-pv-code-btn"
                    data-active={control.showSource ? '' : undefined}
                    title={control.showSource ? 'Show rendered view' : 'Show source'}
                    aria-label={control.showSource ? 'Show rendered view' : 'Show source'}
                    aria-pressed={control.showSource}
                    onclick={() => control.toggleSource()}
                  >
                    &lt;/&gt;
                  </button>
                {/if}
                <Button variant="ghost" size="sm" icon="refresh" label="Reload file" onclick={refreshCurrent} />
                <Button
                  variant="ghost"
                  size="sm"
                  icon="copy"
                  label="Copy file path"
                  onclick={() => void control.copyPath(toaster)}
                />
                <Button
                  variant="ghost"
                  size="sm"
                  icon="folder-open"
                  label="Reveal in Explorer"
                  onclick={() => void control.revealInExplorer(store, toaster)}
                />
                <Button
                  variant="ghost"
                  size="sm"
                  icon="external"
                  label="Open in editor"
                  onclick={() => void control.openInEditor(store, toaster, activeLine)}
                />
              </div>
            </div>

            <div class="eliv-pv-stage">
              {#if control.loading && control.file === null}
                <div class="eliv-pv-state">Loading preview…</div>
              {:else if control.error !== null && control.file === null}
                <div class="eliv-pv-state">
                  <Notice tone="fail" title="Could not open file">{control.error}</Notice>
                </div>
              {:else if control.file !== null}
                {#if control.file.kind === 'html'}
                  {#if control.showSource}
                    <CodePreview
                      content={control.file.content ?? ''}
                      language="xml"
                      {activeLine}
                      jumpSeq={store.previewJumpSeq}
                      truncated={control.file.truncated}
                      wrap={control.codeWrap}
                    />
                  {:else}
                    <HtmlPreview
                      content={control.file.content ?? ''}
                      title={control.file.name}
                      reloadKey={control.iframeKey}
                      oninteract={() => store.pinPreviewTab()}
                    />
                  {/if}
                {:else if control.file.kind === 'markdown'}
                  {#if control.showSource}
                    <CodePreview
                      content={control.file.content ?? ''}
                      language="markdown"
                      {activeLine}
                      jumpSeq={store.previewJumpSeq}
                      truncated={control.file.truncated}
                      wrap={control.codeWrap}
                    />
                  {:else}
                    <MarkdownPreview
                      content={control.file.content ?? ''}
                      filePath={control.file.path}
                      onOpenFile={(path, line, baseFile) => openSessionFile(path, line, baseFile)}
                    />
                  {/if}
                {:else if control.file.kind === 'image'}
                  <ImagePreview
                    src={store.api.previewRawUrl(control.file.path, session.id, control.file.mtime_ms || activeRev)}
                    name={control.file.name}
                    viewport={control.viewport}
                    scale={control.displayScale}
                    isFit={control.isFit}
                    isActual={control.isActual}
                    isCentered={control.isCentered}
                    stageSize={control.stageSize}
                    dims={control.imageDims}
                    onDims={(dims) => control.setImageDims(dims)}
                    onStageResize={(size) => control.setStageSize(size)}
                    onWheelZoom={(dy, mode, ctrl, offset) => control.zoomByWheel(dy, mode, ctrl, offset)}
                    onPan={(dx, dy) => control.panBy(dx, dy)}
                    onDoubleClick={(offset) => control.doubleClickAt(offset)}
                    onZoomIn={() => control.zoomIn()}
                    onZoomOut={() => control.zoomOut()}
                    onCenter={() => control.centerImage()}
                    onFit={() => control.zoomFit()}
                    onActual={() => control.zoomActual()}
                  />
                {:else if control.file.kind === 'code'}
                  <CodePreview
                    content={control.file.content ?? ''}
                    language={control.file.language}
                    {activeLine}
                    jumpSeq={store.previewJumpSeq}
                    truncated={control.file.truncated}
                    wrap={control.codeWrap}
                  />
                {:else}
                  <div class="eliv-pv-state">
                    <Notice tone="info" title="Binary file">
                      {control.file.mime} · {formatBytes(control.file.size)}
                    </Notice>
                  </div>
                {/if}
              {/if}
            </div>
          {/if}

          {#if terminalTabs.length > 0}
            <div
              class="eliv-pv-term-pane"
              data-hidden={activeTerminalTab === null ? '' : undefined}
              inert={activeTerminalTab === null}
            >
              {#if activeTerminalTab !== null}
                <div class="eliv-pv-filebar">
                  <div class="eliv-pv-crumb-wrap" title={activeTerminalTab.cwd}>
                    <span class="eliv-pv-tab-term" aria-hidden="true"><Icon name="terminal" /></span>
                    <span class="eliv-pv-crumb-leaf">{activeTerminalTab.title}</span>
                    <PathText path={activeTerminalTab.cwd} class="eliv-pv-term-cwd" />
                  </div>
                  <div class="eliv-pv-filebar-acts">
                    <Button
                      variant="ghost"
                      size="sm"
                      icon="folder-open"
                      label="Open folder in Explorer"
                      onclick={() => void revealPath(activeTerminalTab.cwd)}
                    />
                    <CopyButton text={activeTerminalTab.cwd} label="Copy working directory" />
                    <Button
                      variant="ghost"
                      size="sm"
                      icon="plus"
                      label="New side terminal in this folder"
                      onclick={() =>
                        void store.openSideTerminal({ cwd: activeTerminalTab.cwd, forceNew: true }, toaster)}
                    />
                  </div>
                </div>
              {/if}
              <div class="eliv-pv-term-stage">
                {#each terminalTabs as tab (tab.ptyId)}
                  {@render terminalTab?.(tab.ptyId, isVisible && activeTerminalTab?.id === tab.id, session.id)}
                {/each}
              </div>
            </div>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
</aside>
