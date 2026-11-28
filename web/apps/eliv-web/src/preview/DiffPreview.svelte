<script lang="ts">
  import { untrack } from 'svelte';
  import { Button, Notice, useToaster } from 'veil-ui';
  import {
    formatPathBreadcrumb,
    useWorkbench,
    type DiffMode,
    type DiffWorkspaceTab,
    type GitFileDiff,
  } from '$core';

  let {
    tab,
    sessionId,
    onOpenFile,
  }: {
    tab: DiffWorkspaceTab;
    sessionId: string;
    onOpenFile: (path: string) => void;
  } = $props();

  const store = useWorkbench();
  const toaster = useToaster();

  let diff = $state.raw<GitFileDiff | null>(null);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let loadEpoch = 0;

  const breadcrumb = $derived(formatPathBreadcrumb(tab.relPath));
  const breadcrumbParents = $derived(breadcrumb.length > 1 ? breadcrumb.slice(0, -1).join(' › ') : null);
  const breadcrumbLeaf = $derived(breadcrumb.at(-1) ?? tab.relPath);
  const activeMode = $derived(diff?.mode ?? tab.mode);
  const activeBase = $derived(diff?.base_ref ?? tab.baseRef);

  async function loadDiff(mode: DiffMode = tab.mode): Promise<void> {
    const epoch = ++loadEpoch;
    loading = true;
    error = null;
    try {
      const result = await store.api.getSessionDiff(sessionId, tab.relPath, {
        repo: tab.repoRoot,
        mode,
        base: mode === 'branch' ? tab.baseRef : null,
      });
      if (epoch !== loadEpoch) return;
      diff = result;
    } catch (err) {
      if (epoch !== loadEpoch) return;
      error = err instanceof Error ? err.message : 'Failed to load diff';
      diff = null;
    } finally {
      if (epoch === loadEpoch) loading = false;
    }
  }

  $effect(() => {
    void sessionId;
    void tab.id;
    void tab.mode;
    void tab.baseRef;
    untrack(() => {
      void loadDiff(tab.mode);
    });
  });

  function switchMode(mode: DiffMode): void {
    if (mode === tab.mode) return;
    store.openDiffTab({
      repoRoot: tab.repoRoot,
      repoLabel: tab.repoLabel,
      relPath: tab.relPath,
      filePath: tab.filePath,
      mode,
      baseRef: mode === 'branch' ? tab.baseRef : null,
    });
  }

  async function openInEditor(): Promise<void> {
    try {
      await store.api.openInEditor({ path: tab.filePath, session_id: sessionId });
      toaster.show(`Opened ${breadcrumbLeaf} in editor`);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Failed to launch editor');
    }
  }

  async function revealInExplorer(): Promise<void> {
    try {
      await store.api.revealInExplorer({ path: tab.filePath, session_id: sessionId });
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Failed to reveal in Explorer');
    }
  }

  function diffLineKind(line: string): 'add' | 'remove' | 'hunk' | 'meta' | 'ctx' {
    if (line.startsWith('@@')) return 'hunk';
    if (line.startsWith('+++') || line.startsWith('---') || line.startsWith('diff --git') || line.startsWith('index ')) {
      return 'meta';
    }
    if (line.startsWith('+')) return 'add';
    if (line.startsWith('-')) return 'remove';
    return 'ctx';
  }

  const visibleLines = $derived.by((): readonly string[] => {
    if (diff === null || diff.diff.trim() === '') return [];
    return diff.diff.split(/\r?\n/u).filter((line) => diffLineKind(line) !== 'meta');
  });
</script>

<div class="eliv-pv-filebar">
  <div class="eliv-pv-crumb-wrap" title={`${tab.repoLabel}/${tab.relPath}`}>
    <div class="eliv-pv-crumb">
      {#if breadcrumbParents !== null}
        <span class="eliv-pv-crumb-dir">{breadcrumbParents}</span>
        <span class="eliv-pv-crumb-sep" aria-hidden="true">›</span>
      {/if}
      <span class="eliv-pv-crumb-leaf">{breadcrumbLeaf}</span>
    </div>
    {#if activeMode === 'branch' && activeBase !== null}
      <span class="eliv-pv-meta">vs {activeBase}</span>
    {/if}
  </div>

  <div class="eliv-pv-filebar-acts">
    <div class="eliv-pv-mode-pills" role="group" aria-label="Diff comparison base">
      <button
        type="button"
        class="eliv-pv-mode-pill"
        data-active={tab.mode === 'working' ? '' : undefined}
        onclick={() => switchMode('working')}
      >
        Working
      </button>
      <button
        type="button"
        class="eliv-pv-mode-pill"
        data-active={tab.mode === 'branch' ? '' : undefined}
        onclick={() => switchMode('branch')}
      >
        Branch
      </button>
    </div>
    <Button variant="ghost" size="sm" icon="eye" label="Open full file" onclick={() => onOpenFile(tab.filePath)} />
    <Button variant="ghost" size="sm" icon="refresh" label="Reload diff" onclick={() => void loadDiff(tab.mode)} />
    <Button
      variant="ghost"
      size="sm"
      icon="folder-open"
      label="Reveal in Explorer"
      onclick={() => void revealInExplorer()}
    />
    <Button variant="ghost" size="sm" icon="external" label="Open in editor" onclick={() => void openInEditor()} />
  </div>
</div>

<div class="eliv-pv-stage">
  {#if loading && diff === null}
    <div class="eliv-pv-state">Loading diff…</div>
  {:else if error !== null}
    <div class="eliv-pv-state">
      <Notice tone="fail" title="Could not load diff">{error}</Notice>
    </div>
  {:else if diff?.binary}
    <div class="eliv-pv-state">
      <Notice tone="info" title="Binary file changed">No textual diff available for binary files.</Notice>
    </div>
  {:else if visibleLines.length === 0}
    <div class="eliv-pv-state">No changes in {tab.mode === 'branch' ? 'branch' : 'working tree'} view.</div>
  {:else}
    <div class="eliv-pv-diff-scroll">
      {#each visibleLines as line, idx (idx)}
        <div class="eliv-pv-diff-line" data-kind={diffLineKind(line)}>{line || ' '}</div>
      {/each}
      {#if diff?.truncated}
        <div class="eliv-pv-tree-note">Diff truncated at 256 KiB.</div>
      {/if}
    </div>
  {/if}
</div>
