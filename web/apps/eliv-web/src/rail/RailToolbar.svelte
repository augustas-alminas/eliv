<script lang="ts">
  import { Badge, Icon, Popover } from 'veil-ui';
  import { CompactedMark, isCompacted, isSearchable, projectMonogram, projectTone, useWorkbench } from '$core';

  let {
    search = $bindable(''),
    onFilterChange,
  }: {
    search?: string;
    onFilterChange?: () => void;
  } = $props();

  const store = useWorkbench();
  let projectQuery = $state('');

  const isFlat = $derived(store.railMode === 'flat');
  const activeFilterProject = $derived(
    store.railProjectFilter === null ? undefined : store.projectById.get(store.railProjectFilter),
  );
  const compactedCount = $derived(store.rootSessions.filter((s) => isCompacted(s)).length);
  const filtered = $derived(store.railProjectFilter !== null || store.railStateFilter !== null);
  const filteredProjects = $derived.by(() => {
    const q = projectQuery.trim().toLowerCase();
    if (q === '') return store.projects;
    return store.projects.filter(
      (p) => p.name.toLowerCase().includes(q) || p.root_path.toLowerCase().includes(q),
    );
  });

  function chooseProjectFilter(projectId: string | null, close: () => void): void {
    store.railProjectFilter = projectId;
    if (projectId !== null && !isFlat) store.setRailMode('flat');
    projectQuery = '';
    onFilterChange?.();
    close();
  }

  function searchTranscripts(): void {
    if (!isSearchable(search)) return;
    store.search.setQuery(store.api, search);
    store.view = 'search';
  }

  function toggleCompacted(close: () => void): void {
    store.railStateFilter = store.railStateFilter === null ? 'compacted' : null;
    onFilterChange?.();
    close();
  }

  function openImport(close: () => void): void {
    const target = store.railProjectFilter ?? store.selectedSession?.project_id ?? store.projects[0]?.id;
    close();
    if (target !== undefined) store.openImportSessions(target);
  }
</script>

<div class="eliv-rail-bar">
  <label class="eliv-rail-search-wrap">
    <Icon name="search" />
    <input
      class="eliv-rail-search"
      type="search"
      bind:value={search}
      placeholder="Search"
      aria-label="Search sessions"
      onkeydown={(event) => {
        if (event.key === 'Enter') searchTranscripts();
      }}
    />
  </label>

  <div class="eliv-rail-bar-acts">
    <div class="eliv-rail-filter-pop" data-filtered={filtered ? '' : undefined}>
      <Popover
        label="Filter sessions"
        icon="filter"
        words={false}
        variant={filtered ? 'secondary' : 'ghost'}
        size="sm"
        align="end"
      >
        {#snippet children(close)}
          <div class="eliv-rail-pop">
            <button
              type="button"
              class="eliv-rail-pop-row"
              aria-pressed={store.railStateFilter === 'compacted'}
              data-active={store.railStateFilter === 'compacted' ? '' : undefined}
              onclick={() => toggleCompacted(close)}
            >
              <span class="eliv-rail-pop-icon"><CompactedMark /></span>
              <span class="eliv-rail-pop-name">Compacted</span>
              {#if store.railStateFilter === 'compacted'}
                <span class="eliv-rail-pop-check"><Icon name="check" /></span>
              {:else if compactedCount > 0}
                <Badge value={compactedCount} />
              {/if}
            </button>

            <div class="eliv-rail-pop-sep" role="separator"></div>

            <div class="eliv-rail-pop-search-wrap">
              <Icon name="search" />
              <input
                class="eliv-rail-pop-search"
                type="search"
                bind:value={projectQuery}
                placeholder="Search projects…"
                aria-label="Search projects"
              />
            </div>

            <div class="eliv-rail-pop-list" role="listbox" aria-label="Filter by project">
              <button
                type="button"
                role="option"
                aria-selected={store.railProjectFilter === null}
                class="eliv-rail-pop-row"
                data-active={store.railProjectFilter === null ? '' : undefined}
                onclick={() => chooseProjectFilter(null, close)}
              >
                <span class="eliv-rail-pop-icon"><Icon name="folder" /></span>
                <span class="eliv-rail-pop-name">All projects</span>
                {#if store.railProjectFilter === null}
                  <span class="eliv-rail-pop-check"><Icon name="check" /></span>
                {/if}
              </button>

              {#each filteredProjects as project (project.id)}
                {@const selected = store.railProjectFilter === project.id}
                <button
                  type="button"
                  role="option"
                  aria-selected={selected}
                  class="eliv-rail-pop-row"
                  data-active={selected ? '' : undefined}
                  onclick={() => chooseProjectFilter(project.id, close)}
                >
                  <span class="eliv-rail-pop-mono" data-tone={projectTone(project.id)}>
                    {projectMonogram(project.name)}
                  </span>
                  <span class="eliv-rail-pop-name">{project.name}</span>
                  {#if selected}
                    <span class="eliv-rail-pop-check"><Icon name="check" /></span>
                  {/if}
                </button>
              {/each}
            </div>

            <div class="eliv-rail-pop-sep" role="separator"></div>

            <div class="eliv-rail-pop-foot">
              <button
                type="button"
                class="eliv-rail-pop-row"
                onclick={() => {
                  close();
                  store.openAddProject();
                }}
              >
                <span class="eliv-rail-pop-icon"><Icon name="plus" /></span>
                <span class="eliv-rail-pop-name">Add project…</span>
              </button>
              {#if store.projects.length > 0 && store.profiles.some((p) => p.supports_import)}
                <button type="button" class="eliv-rail-pop-row" onclick={() => openImport(close)}>
                  <span class="eliv-rail-pop-icon"><Icon name="download" /></span>
                  <span class="eliv-rail-pop-name">Import sessions…</span>
                </button>
              {/if}
            </div>
          </div>
        {/snippet}
      </Popover>
    </div>

    <button
      type="button"
      class="eliv-rail-icon-btn"
      data-active={!isFlat ? '' : undefined}
      title={isFlat ? 'Group by project' : 'Flat chronological list'}
      aria-label={isFlat ? 'Group by project' : 'Flat chronological list'}
      aria-pressed={!isFlat}
      onclick={() => store.setRailMode(isFlat ? 'grouped' : 'flat')}
    >
      <Icon name={isFlat ? 'folder' : 'menu'} />
    </button>

    {#if store.showWorkflowsChrome}
      <button
        type="button"
        class="eliv-rail-icon-btn"
        title="Run Action (Ctrl+Shift+A)"
        aria-label="Run Action"
        onclick={() => store.openWorkflows('actions')}
      >
        <Icon name="play" />
      </button>
    {/if}

    <button
      type="button"
      class="eliv-rail-icon-btn eliv-rail-new-btn"
      title="New session (Ctrl+N)"
      aria-label="New session"
      onclick={() => store.openNewSession(store.railProjectFilter)}
    >
      <svg class="eliv-rail-compose" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" aria-hidden="true">
        <path d="M9.5 2.5H4a1.5 1.5 0 0 0-1.5 1.5v8A1.5 1.5 0 0 0 4 13.5h8a1.5 1.5 0 0 0 1.5-1.5V6.5" />
        <path d="M11.2 2.3a1.1 1.1 0 0 1 1.55 1.55L7.6 9l-2.1.55.55-2.1Z" />
      </svg>
    </button>
  </div>
</div>

{#if isSearchable(search)}
  <button type="button" class="eliv-rail-deep-search" onclick={searchTranscripts}>
    <Icon name="search" />
    <span class="eliv-rail-deep-search-text">Search transcripts for “{search.trim()}”</span>
    <Icon name="arrow-right" />
  </button>
{/if}

{#if filtered}
  <div class="eliv-rail-filter-chip-row">
    {#if store.railStateFilter === 'compacted'}
      <span class="eliv-rail-filter-chip">
        <span class="eliv-rail-pop-icon"><CompactedMark /></span>
        <span class="eliv-rail-filter-chip-name">Compacted</span>
        <button
          type="button"
          class="eliv-rail-filter-chip-x"
          aria-label="Clear compacted filter"
          onclick={() => {
            store.railStateFilter = null;
            onFilterChange?.();
          }}
        >
          <Icon name="x" />
        </button>
      </span>
    {/if}
    {#if activeFilterProject !== undefined}
    <span class="eliv-rail-filter-chip">
      <span class="eliv-rail-pop-mono" data-tone={projectTone(activeFilterProject.id)}>
        {projectMonogram(activeFilterProject.name)}
      </span>
      <span class="eliv-rail-filter-chip-name">{activeFilterProject.name}</span>
      <button
        type="button"
        class="eliv-rail-filter-chip-x"
        aria-label="Clear project filter"
        onclick={() => {
          store.railProjectFilter = null;
          onFilterChange?.();
        }}
      >
        <Icon name="x" />
      </button>
    </span>
    {/if}
  </div>
{/if}
