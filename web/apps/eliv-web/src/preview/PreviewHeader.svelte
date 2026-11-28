<script lang="ts">
  import { Button, Icon, Popover, useToaster } from 'veil-ui';
  import {
    classifyFileBadge,
    formatWorkspaceTabLabels,
    normalizePathKey,
    pathBaseName,
    pathParentDir,
    useWorkbench,
    type WorkspaceTab,
  } from '$core';

  const store = useWorkbench();
  const toaster = useToaster();

  const session = $derived(store.selectedSession);
  const openTabs = $derived(store.openTabs);
  const activeTab = $derived(store.activeTab);
  const tabLabels = $derived(formatWorkspaceTabLabels(openTabs));
  const openFileKeys = $derived(
    new Set(openTabs.filter((t) => t.kind === 'file').map((t) => normalizePathKey(t.path))),
  );
  const activeFileKey = $derived(activeTab?.kind === 'file' ? normalizePathKey(activeTab.path) : '');

  function tabFallbackLabel(tab: WorkspaceTab): string {
    if (tab.kind === 'terminal') return tab.title;
    return pathBaseName(tab.kind === 'file' ? tab.path : tab.relPath);
  }

  function tabTooltip(tab: WorkspaceTab): string {
    if (tab.kind === 'terminal') return `${tab.title} — ${tab.cwd}`;
    if (tab.kind === 'file') return tab.path;
    return `${tab.repoLabel}/${tab.relPath} (${tab.mode} diff)`;
  }
</script>

<header class="eliv-preview-head">
  <div class="eliv-preview-head-left">
    {#if session !== undefined}
      <Button
        variant={store.fileTreeOpen ? 'secondary' : 'ghost'}
        size="sm"
        icon="folder"
        label={store.fileTreeOpen ? 'Hide file tree' : 'Show file tree'}
        onclick={() => store.toggleFileTree()}
      />
    {/if}

    {#if session !== undefined && openTabs.length > 0}
      <div class="eliv-pv-tabs" role="tablist" aria-label="Open tabs">
        {#each openTabs as tab (tab.id)}
          {@const active = activeTab?.id === tab.id}
          {@const label = tabLabels.get(tab.id) ?? tabFallbackLabel(tab)}
          {@const badge = tab.kind === 'file' ? classifyFileBadge(tab.path) : null}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="eliv-pv-tab"
            data-active={active ? '' : undefined}
            data-kind={tab.kind}
            data-preview={tab.preview === true ? '' : undefined}
            onmousedown={(event) => {
              if (event.button === 1) event.preventDefault();
            }}
            onauxclick={(event) => {
              if (event.button === 1) {
                event.preventDefault();
                store.closePreviewTab(tab.id);
              }
            }}
          >
            <button
              type="button"
              role="tab"
              aria-selected={active}
              class="eliv-pv-tab-btn"
              title={tabTooltip(tab)}
              onclick={() => store.selectPreviewTab(tab.id)}
              ondblclick={() => store.pinPreviewTab(tab.id)}
            >
              {#if tab.kind === 'terminal'}
                <span class="eliv-pv-tab-term" aria-hidden="true"><Icon name="terminal" /></span>
              {:else if tab.kind === 'diff'}
                <span class="eliv-pv-tab-diff" aria-hidden="true"><Icon name="branch" /></span>
              {:else if badge !== null}
                <span class="eliv-file-badge" data-tone={badge.tone} aria-hidden="true">{badge.label}</span>
              {:else}
                <Icon name="file" />
              {/if}
              <span class="eliv-pv-tab-label">{label}</span>
            </button>
            <button
              type="button"
              class="eliv-pv-tab-close"
              aria-label={`Close ${label}`}
              onclick={() => store.closePreviewTab(tab.id)}
            >
              <Icon name="x" />
            </button>
          </div>
        {/each}
      </div>
    {:else}
      <span class="eliv-preview-title">Panel</span>
    {/if}

    {#if session !== undefined}
      <Popover
        label="Open file or jump to repo"
        icon="plus"
        words={false}
        variant="ghost"
        size="sm"
        align="end"
        title="Open file or jump to repo"
      >
        {#snippet children(close)}
          <div class="eliv-pv-files-pop">
            <button
              type="button"
              class="eliv-pv-pop-item"
              onclick={() => {
                void store.openSideTerminal({ forceNew: true }, toaster);
                close();
              }}
            >
              <Icon name="terminal" />
              <span class="eliv-pv-pop-info">
                <span class="eliv-pv-pop-name">New terminal</span>
                <span class="eliv-pv-pop-dir">Open companion shell (Ctrl+`)</span>
              </span>
            </button>

            <button
              type="button"
              class="eliv-pv-pop-item"
              data-active={store.fileTreeOpen ? '' : undefined}
              onclick={() => {
                store.toggleFileTree();
                close();
              }}
            >
              <Icon name="folder" />
              <span class="eliv-pv-pop-info">
                <span class="eliv-pv-pop-name">{store.fileTreeOpen ? 'Hide file tree' : 'Browse files'}</span>
                <span class="eliv-pv-pop-dir">Toggle docked project tree</span>
              </span>
            </button>

            {#if store.activity.repos.length > 0}
              <div class="eliv-pv-pop-sep" role="separator"></div>
              <div class="eliv-pv-pop-heading">Active repos</div>
              {#each store.activity.repos as repo (repo.repo_root)}
                <button
                  type="button"
                  class="eliv-pv-pop-item"
                  data-active={store.fileTreeRoot === repo.repo_root ? '' : undefined}
                  title={repo.repo_root}
                  onclick={() => {
                    store.setFileTreeRoot(repo.repo_root);
                    close();
                  }}
                >
                  <Icon name="branch" />
                  <span class="eliv-pv-pop-info">
                    <span class="eliv-pv-pop-name">{repo.label}</span>
                    <span class="eliv-pv-pop-dir">Browse in file tree</span>
                  </span>
                </button>
              {/each}
            {/if}

            {#if store.sessionFiles.length > 0}
              <div class="eliv-pv-pop-sep" role="separator"></div>
              <div class="eliv-pv-pop-heading">Outputs</div>
              {#each store.sessionFiles as file (file.id)}
                {@const key = normalizePathKey(file.path)}
                {@const display = file.rel_path ?? file.path}
                {@const base = pathBaseName(display)}
                {@const dir = pathParentDir(display)}
                {@const badge = classifyFileBadge(display)}
                <button
                  type="button"
                  class="eliv-pv-pop-item"
                  data-active={key === activeFileKey ? '' : undefined}
                  title={file.path}
                  onclick={() => {
                    store.openPreviewFile(file.path, { line: file.line });
                    close();
                  }}
                >
                  {#if badge !== null}
                    <span class="eliv-file-badge" data-tone={badge.tone} aria-hidden="true">{badge.label}</span>
                  {:else}
                    <Icon name="file" />
                  {/if}
                  <span class="eliv-pv-pop-info">
                    <span class="eliv-pv-pop-name">
                      {base}{#if file.line !== null}<span class="eliv-pv-pop-line">:{file.line}</span>{/if}
                    </span>
                    {#if dir !== null}
                      <span class="eliv-pv-pop-dir">{dir}</span>
                    {/if}
                  </span>
                  {#if openFileKeys.has(key)}
                    <span class="eliv-pv-pop-dot" aria-label="Open tab"></span>
                  {/if}
                </button>
              {/each}
            {/if}
          </div>
        {/snippet}
      </Popover>
    {/if}
  </div>

  <div class="eliv-preview-acts">
    {#if store.workbenchLayout.previewMode === 'dock'}
      <Button
        variant="ghost"
        size="sm"
        icon={store.previewIsWide ? 'chevron-right' : 'chevron-left'}
        label={store.previewIsWide ? 'Compact panel' : 'Expand panel'}
        onclick={() => store.togglePreviewWide()}
      />
    {/if}
    <Button variant="ghost" size="sm" icon="x" label="Close panel" onclick={() => store.togglePreview()} />
  </div>
</header>
