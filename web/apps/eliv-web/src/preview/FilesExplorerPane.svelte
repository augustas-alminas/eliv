<script lang="ts">
  import { untrack } from 'svelte';
  import { Button, Icon, Select, type SelectOption } from 'veil-ui';
  import { classifyFileBadge, normalizePathKey, useWorkbench, type TreeEntry } from '$core';
  import { formatBytes } from './preview-control.svelte';

  let {
    projectId,
    projectName,
    sessionId,
    onOpenFile,
  }: {
    projectId: string;
    projectName: string;
    sessionId: string;
    onOpenFile: (path: string, pin?: boolean) => void;
  } = $props();

  const store = useWorkbench();

  let filter = $state('');
  let showAll = $state(false);
  let expanded = $state<ReadonlySet<string>>(new Set());
  let childrenByDir = $state<ReadonlyMap<string, readonly TreeEntry[]>>(new Map());
  let truncatedDirs = $state<ReadonlySet<string>>(new Set());
  let loadingDirs = $state<ReadonlySet<string>>(new Set());
  let error = $state<string | null>(null);
  let loadEpoch = 0;

  const activeRoot = $derived(store.fileTreeRoot);
  const repoShortcuts = $derived(store.activity.repos);
  const gitStatusByPath = $derived(store.activity.statusByPath);
  const activeFileKey = $derived(store.activePreviewFile === null ? '' : normalizePathKey(store.activePreviewFile));

  async function loadDir(dir: string): Promise<void> {
    const epoch = loadEpoch;
    const pid = projectId;
    const includeAll = showAll;
    const root = activeRoot;
    const sid = sessionId;
    loadingDirs = new Set([...loadingDirs, dir]);
    if (dir === '') error = null;
    try {
      const res = await store.api.getProjectTree(pid, dir, includeAll, { root, sessionId: sid });
      if (epoch !== loadEpoch) return;
      childrenByDir = new Map([...childrenByDir, [dir, res.entries]]);
      const nextTrunc = new Set(truncatedDirs);
      if (res.truncated) nextTrunc.add(dir);
      else nextTrunc.delete(dir);
      truncatedDirs = nextTrunc;
    } catch (err) {
      if (epoch !== loadEpoch) return;
      if (dir === '') error = err instanceof Error ? err.message : 'Failed to list files';
    } finally {
      if (epoch === loadEpoch) {
        const nextLoad = new Set(loadingDirs);
        nextLoad.delete(dir);
        loadingDirs = nextLoad;
      }
    }
  }

  function resetAndLoad(): void {
    loadEpoch += 1;
    expanded = new Set();
    childrenByDir = new Map();
    truncatedDirs = new Set();
    loadingDirs = new Set();
    error = null;
    void loadDir('');
  }

  $effect(() => {
    void projectId;
    void showAll;
    void activeRoot;
    untrack(() => {
      resetAndLoad();
    });
  });

  function toggleDir(relPath: string): void {
    const next = new Set(expanded);
    if (next.has(relPath)) {
      next.delete(relPath);
      expanded = next;
      return;
    }
    next.add(relPath);
    expanded = next;
    if (!childrenByDir.has(relPath)) void loadDir(relPath);
  }

  const rootOptions = $derived<readonly SelectOption[]>([
    { value: '', label: projectName },
    ...repoShortcuts.map((repo) => ({ value: repo.repo_root, label: repo.label })),
  ]);

  function onRootChange(next: string): void {
    store.setFileTreeRoot(next === '' ? null : next);
  }

  const normalizedQuery = $derived(filter.trim().toLowerCase());
  const filteredEntries = $derived.by((): readonly TreeEntry[] => {
    if (normalizedQuery === '') return [];
    const matches: TreeEntry[] = [];
    for (const list of childrenByDir.values()) {
      for (const entry of list) {
        if (entry.rel_path.toLowerCase().includes(normalizedQuery)) matches.push(entry);
      }
    }
    return matches.slice(0, 200);
  });
</script>

{#snippet renderLevel(dir: string, depth: number)}
  {@const entries = childrenByDir.get(dir) ?? []}
  {#each entries as entry (entry.rel_path)}
    {#if entry.is_dir}
      {@const isOpen = expanded.has(entry.rel_path)}
      <button
        type="button"
        class="eliv-pv-tree-row"
        style:padding-left={`${String(8 + depth * 12)}px`}
        title={entry.rel_path}
        aria-expanded={isOpen}
        onclick={() => toggleDir(entry.rel_path)}
      >
        <span class="eliv-pv-tree-chev" data-open={isOpen ? '' : undefined}>
          <Icon name="chevron-right" />
        </span>
        <span class="eliv-pv-tree-folder"><Icon name="folder" /></span>
        <span class="eliv-pv-tree-name">{entry.name}</span>
      </button>
      {#if isOpen}
        {#if loadingDirs.has(entry.rel_path) && !childrenByDir.has(entry.rel_path)}
          <div class="eliv-pv-tree-note" style:padding-left={`${String(22 + depth * 12)}px`}>Loading…</div>
        {:else if (childrenByDir.get(entry.rel_path)?.length ?? 0) === 0}
          <div class="eliv-pv-tree-note" style:padding-left={`${String(22 + depth * 12)}px`}>Empty folder</div>
        {:else}
          {@render renderLevel(entry.rel_path, depth + 1)}
        {/if}
      {/if}
    {:else}
      {@const badge = classifyFileBadge(entry.name)}
      {@const key = normalizePathKey(entry.path)}
      {@const gitCode = gitStatusByPath.get(key)}
      <button
        type="button"
        class="eliv-pv-tree-row"
        data-active={key === activeFileKey ? '' : undefined}
        style:padding-left={`${String(20 + depth * 12)}px`}
        title={entry.rel_path}
        onclick={() => onOpenFile(entry.path, false)}
        ondblclick={() => onOpenFile(entry.path, true)}
      >
        {#if badge !== null}
          <span class="eliv-file-badge" data-tone={badge.tone} aria-hidden="true">{badge.label}</span>
        {:else}
          <span class="eliv-pv-tree-file-ico"><Icon name="file" /></span>
        {/if}
        <span class="eliv-pv-tree-name">{entry.name}</span>
        {#if gitCode !== undefined}
          <span class="eliv-pv-tree-git" data-code={gitCode}>{gitCode === '?' ? 'U' : gitCode}</span>
        {:else if entry.size !== null}
          <span class="eliv-pv-tree-size">{formatBytes(entry.size)}</span>
        {/if}
      </button>
    {/if}
  {/each}
  {#if truncatedDirs.has(dir)}
    <div class="eliv-pv-tree-note" style:padding-left={`${String(20 + depth * 12)}px`}>Showing first 500 entries</div>
  {/if}
{/snippet}

<div class="eliv-pv-tool-pane">
  {#if repoShortcuts.length > 0}
    <div class="eliv-pv-root-bar">
      <Icon name="branch" />
      <div class="eliv-pv-root-picker">
        <Select
          value={activeRoot ?? ''}
          options={rootOptions}
          label="File tree root"
          quiet
          onchange={onRootChange}
        />
      </div>
      <Button
        variant="ghost"
        size="sm"
        icon="chevron-left"
        label="Collapse file explorer"
        onclick={() => store.toggleFileTree()}
      />
    </div>
  {/if}

  <div class="eliv-pv-tree-bar">
    <div class="eliv-pv-filter-wrap">
      <Icon name="search" />
      <input
        class="eliv-pv-filter-input"
        type="search"
        bind:value={filter}
        placeholder="Filter loaded…"
        aria-label="Filter loaded project files"
      />
    </div>
    <div class="eliv-pv-filebar-acts">
      <Button
        variant={showAll ? 'secondary' : 'ghost'}
        size="sm"
        onclick={() => {
          showAll = !showAll;
        }}
      >
        All
      </Button>
      <Button variant="ghost" size="sm" icon="refresh" label="Refresh files" onclick={resetAndLoad} />
      {#if repoShortcuts.length === 0}
        <Button
          variant="ghost"
          size="sm"
          icon="chevron-left"
          label="Collapse file explorer"
          onclick={() => store.toggleFileTree()}
        />
      {/if}
    </div>
  </div>

  <div class="eliv-pv-tree-scroll">
    {#if loadingDirs.has('') && !childrenByDir.has('')}
      <div class="eliv-pv-state">Loading files…</div>
    {:else if error !== null}
      <div class="eliv-pv-state">{error}</div>
    {:else if normalizedQuery !== ''}
      {#if filteredEntries.length === 0}
        <div class="eliv-pv-state">No matches in loaded folders. Expand folders to search deeper.</div>
      {:else}
        {#each filteredEntries as entry (entry.rel_path)}
          {@const badge = entry.is_dir ? null : classifyFileBadge(entry.name)}
          {@const gitCode = entry.is_dir ? undefined : gitStatusByPath.get(normalizePathKey(entry.path))}
          <button
            type="button"
            class="eliv-pv-tree-row"
            title={entry.rel_path}
            onclick={() => (entry.is_dir ? toggleDir(entry.rel_path) : onOpenFile(entry.path, false))}
            ondblclick={() => {
              if (!entry.is_dir) onOpenFile(entry.path, true);
            }}
          >
            {#if entry.is_dir}
              <span class="eliv-pv-tree-folder"><Icon name="folder" /></span>
            {:else if badge !== null}
              <span class="eliv-file-badge" data-tone={badge.tone} aria-hidden="true">{badge.label}</span>
            {:else}
              <span class="eliv-pv-tree-file-ico"><Icon name="file" /></span>
            {/if}
            <span class="eliv-pv-tree-name">{entry.rel_path}</span>
            {#if gitCode !== undefined}
              <span class="eliv-pv-tree-git" data-code={gitCode}>{gitCode === '?' ? 'U' : gitCode}</span>
            {/if}
          </button>
        {/each}
      {/if}
    {:else if (childrenByDir.get('')?.length ?? 0) === 0}
      <div class="eliv-pv-state">Empty directory.</div>
    {:else}
      {@render renderLevel('', 0)}
    {/if}
  </div>
</div>
