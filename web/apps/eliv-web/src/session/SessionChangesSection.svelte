<script lang="ts">
  import { untrack } from 'svelte';
  import { Button, Icon, useToaster } from 'veil-ui';
  import {
    branchAddsInfo,
    classifyFileBadge,
    diffTabId,
    groupByTask,
    pathBaseName,
    pathParentDir,
    PathText,
    repoDisplayName,
    trailingDir,
    useWorkbench,
    type DiffMode,
    type GitChangedFile,
    type GitRepoChangesReport,
  } from '$core';

  let {
    sessionId,
    visible,
    open = true,
    onToggle,
    onExpand,
  }: {
    sessionId: string;
    visible: boolean;
    open?: boolean;
    onToggle?: () => void;
    onExpand?: () => void;
  } = $props();

  const store = useWorkbench();
  const toaster = useToaster();

  let addingRepo = $state(false);
  let repoDraft = $state('');
  let addingBusy = $state(false);
  let sessionOnlyRepos = $state<ReadonlySet<string>>(new Set());
  let collapsedRepos = $state<ReadonlySet<string>>(new Set());

  const activity = $derived(store.activity);
  const report = $derived(activity.changes);
  const groups = $derived(groupByTask(report?.repos ?? []));
  const activeTabId = $derived(store.activeTab?.id ?? null);

  $effect(() => {
    const sid = sessionId;
    const isShown = visible;
    if (!isShown) return;
    untrack(() => {
      if (activity.changes?.session_id !== sid && !activity.loadingChanges) {
        void activity.loadChanges(sid);
      }
    });
  });

  function switchMode(mode: DiffMode): void {
    if (mode === activity.mode && report !== null) return;
    void activity.loadChanges(sessionId, mode);
  }

  function toggleRepoCollapsed(key: string): void {
    const next = new Set(collapsedRepos);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    collapsedRepos = next;
  }

  function toggleSessionOnly(key: string): void {
    const next = new Set(sessionOnlyRepos);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    sessionOnlyRepos = next;
  }

  function visibleFilesFor(repo: GitRepoChangesReport, key: string): readonly GitChangedFile[] {
    if (!sessionOnlyRepos.has(key)) return repo.files;
    return repo.files.filter((f) => f.touched_by_session);
  }

  function hasMixedOwnership(repo: GitRepoChangesReport): boolean {
    let touched = 0;
    let other = 0;
    for (const file of repo.files) {
      if (file.touched_by_session) touched += 1;
      else other += 1;
    }
    return touched > 0 && other > 0;
  }

  function openDiff(repo: GitRepoChangesReport, file: GitChangedFile, preview = true): void {
    if (repo.repo_root === null) return;
    store.openDiffTab({
      repoRoot: repo.repo_root,
      repoLabel: repo.label,
      relPath: file.rel_path,
      filePath: file.path,
      mode: repo.mode,
      baseRef: repo.base_ref,
      preview,
    });
  }

  async function submitAddRepo(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const raw = repoDraft.trim();
    if (raw === '' || addingBusy) return;
    addingBusy = true;
    try {
      const added = await activity.addRepo(sessionId, raw);
      repoDraft = '';
      addingRepo = false;
      toaster.show(`Tracking ${added.label}`);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Could not add repository');
    } finally {
      addingBusy = false;
    }
  }
</script>

<section class="eliv-ss-section">
  <div class="eliv-ss-sec-head">
    <button type="button" class="eliv-ss-collapse-head" aria-expanded={open} onclick={() => onToggle?.()}>
      <span class="eliv-ss-chev" data-open={open ? '' : undefined}>
        <Icon name="chevron-right" />
      </span>
      <span class="eliv-ss-heading">
        Changes
        {#if report !== null && report.total_files > 0}
          <span class="eliv-ss-count">{report.total_files}</span>
        {/if}
      </span>
      {#if !open && report !== null && (report.total_insertions > 0 || report.total_deletions > 0)}
        <span class="eliv-ss-totals eliv-ss-summary-totals">
          {#if report.total_insertions > 0}<span class="eliv-ss-ins">+{report.total_insertions}</span>{/if}
          {#if report.total_deletions > 0}<span class="eliv-ss-del">-{report.total_deletions}</span>{/if}
        </span>
      {/if}
    </button>
    <div class="eliv-ss-sec-acts">
      <Button
        variant={addingRepo ? 'secondary' : 'ghost'}
        size="sm"
        icon="plus"
        label="Track another worktree or repo"
        onclick={() => {
          if (!open) {
            onExpand?.();
            addingRepo = true;
          } else {
            addingRepo = !addingRepo;
          }
        }}
      />
      <Button
        variant="ghost"
        size="sm"
        icon="refresh"
        label="Refresh git changes"
        busy={activity.loadingChanges}
        onclick={() => void activity.loadChanges(sessionId)}
      />
    </div>
  </div>

  {#if open}
    <div class="eliv-ss-mode-row">
    <div class="eliv-ss-mode-pills" role="group" aria-label="Changes comparison mode">
      <button
        type="button"
        class="eliv-ss-mode-pill"
        data-active={activity.mode === 'working' ? '' : undefined}
        onclick={() => switchMode('working')}
      >
        Working
      </button>
      <button
        type="button"
        class="eliv-ss-mode-pill"
        data-active={activity.mode === 'branch' ? '' : undefined}
        onclick={() => switchMode('branch')}
      >
        Branch
      </button>
    </div>
    {#if report !== null && (report.total_insertions > 0 || report.total_deletions > 0)}
      <span class="eliv-ss-totals">
        {#if report.total_insertions > 0}<span class="eliv-ss-ins">+{report.total_insertions}</span>{/if}
        {#if report.total_deletions > 0}<span class="eliv-ss-del">-{report.total_deletions}</span>{/if}
      </span>
    {/if}
  </div>

  {#if addingRepo}
    <form class="eliv-ss-add-repo" onsubmit={(e) => void submitAddRepo(e)}>
      <input
        class="eliv-ss-add-input"
        type="text"
        bind:value={repoDraft}
        placeholder="Path to repo or worktree…"
        aria-label="Worktree or repository path"
      />
      <Button variant="secondary" size="sm" type="submit" busy={addingBusy}>Add</Button>
    </form>
  {/if}

  {#if activity.loadingChanges && report === null}
    <div class="eliv-ss-empty">Checking git status…</div>
  {:else if activity.changesError !== null}
    <div class="eliv-ss-empty">{activity.changesError}</div>
  {:else if report === null || report.repos.length === 0}
    <div class="eliv-ss-empty">
      {report?.layout === 'wrapper' ? 'No changes from this session.' : 'No git repositories tracked.'}
    </div>
  {:else}
    <div class="eliv-ss-repos">
      {#each groups as group (group.task ?? '')}
      {#if group.task !== null}
        <div class="eliv-ss-task" title="Task">{group.task}</div>
      {/if}
      {#each group.items as repo (repo.repo_root ?? repo.label)}
        {@const repoKey = repo.repo_root ?? repo.label}
        {@const collapsed = collapsedRepos.has(repoKey)}
        {@const mixed = hasMixedOwnership(repo)}
        {@const files = visibleFilesFor(repo, repoKey)}
        <div class="eliv-ss-repo">
          <div class="eliv-ss-repo-head">
            <button
              type="button"
              class="eliv-ss-repo-toggle"
              aria-expanded={!collapsed}
              title={repo.repo_root ?? repo.label}
              onclick={() => toggleRepoCollapsed(repoKey)}
            >
              <span class="eliv-ss-chev" data-open={!collapsed ? '' : undefined}>
                <Icon name="chevron-right" />
              </span>
              <PathText path={repoDisplayName(repo.label, group.task)} title={undefined} class="eliv-ss-repo-name" />
              {#if repo.branch !== null && branchAddsInfo(repo.branch, group.task)}
                <span class="eliv-ss-repo-branch">{repo.branch}</span>
              {/if}
            </button>
            {#if repo.repo_root !== null}
              <Button
                variant="ghost"
                size="sm"
                icon="folder"
                label={`Browse ${repo.label} in file tree`}
                onclick={() => store.setFileTreeRoot(repo.repo_root)}
              />
            {/if}
          </div>

          {#if !collapsed}
            {#if repo.base_ref !== null || mixed}
              <div class="eliv-ss-repo-meta">
                {#if repo.base_ref !== null}
                  <span class="eliv-ss-base-pill">vs {repo.base_ref}</span>
                {/if}
                {#if mixed}
                  <button
                    type="button"
                    class="eliv-ss-filter-chip"
                    data-active={sessionOnlyRepos.has(repoKey) ? '' : undefined}
                    onclick={() => toggleSessionOnly(repoKey)}
                  >
                    This session ({repo.files.filter((f) => f.touched_by_session).length})
                  </button>
                {/if}
              </div>
            {/if}

            {#if files.length === 0}
              <div class="eliv-ss-repo-clean">
                {repo.mode === 'branch' ? 'No branch changes.' : 'Clean working tree.'}
              </div>
            {:else}
              <div class="eliv-ss-files">
                {#each files as file (file.rel_path)}
                  {@const badge = classifyFileBadge(file.rel_path)}
                  {@const base = pathBaseName(file.rel_path)}
                  {@const dir = pathParentDir(file.rel_path)}
                  {@const isTabActive = repo.repo_root !== null && activeTabId === diffTabId(repo.repo_root, file.rel_path)}
                  <div class="eliv-ss-file-row">
                    <button
                      type="button"
                      class="eliv-ss-change-btn"
                      data-active={isTabActive ? '' : undefined}
                      data-touched={file.touched_by_session ? '' : undefined}
                      title={file.rel_path}
                      onclick={() => openDiff(repo, file, true)}
                      ondblclick={() => openDiff(repo, file, false)}
                    >
                      <span class="eliv-ss-status" data-code={file.status}>
                        {file.status === '?' ? 'U' : file.status}
                      </span>
                      {#if badge !== null}
                        <span class="eliv-file-badge" data-tone={badge.tone} aria-hidden="true">{badge.label}</span>
                      {/if}
                      <span class="eliv-ss-file-text">
                        <span class="eliv-ss-file-name">{base}</span>
                        {#if dir !== null}
                          <span class="eliv-ss-file-dir">{trailingDir(dir)}</span>
                        {/if}
                      </span>
                      {#if file.insertions !== null && file.insertions > 0}
                        <span class="eliv-ss-ins">+{file.insertions}</span>
                      {/if}
                      {#if file.deletions !== null && file.deletions > 0}
                        <span class="eliv-ss-del">-{file.deletions}</span>
                      {/if}
                    </button>
                    {#if file.status !== 'D'}
                      <button
                        type="button"
                        class="eliv-ss-file-act"
                        aria-label={`Open ${base}`}
                        title={`Open ${base}`}
                        onclick={() => store.openPreviewFile(file.path)}
                      >
                        <Icon name="eye" />
                      </button>
                    {/if}
                  </div>
                {/each}
                {#if repo.truncated}
                  <div class="eliv-ss-repo-clean">Showing first 300 files.</div>
                {/if}
              </div>
            {/if}
          {/if}
        </div>
      {/each}
      {/each}
    </div>
  {/if}
  {/if}
</section>
