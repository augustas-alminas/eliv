<script lang="ts">
  import { Icon, Popover } from 'veil-ui';
  import {
    PathText,
    projectMonogram,
    projectsByRecentActivity,
    projectSessionCounts,
    projectTone,
    useWorkbench,
    type ProjectRecord,
  } from '$core';
  import type { DraftControl } from './draft-control.svelte';
  import './draft-choosers.css';

  let { ctrl }: { ctrl: DraftControl } = $props();

  const store = useWorkbench();
  let query = $state('');
  let cursor = $state(0);

  const projects = $derived.by((): readonly ProjectRecord[] => {
    const needle = query.trim().toLowerCase();
    const recent = projectsByRecentActivity(store.projects, projectSessionCounts(store.rootSessions));
    if (needle === '') return recent;
    return recent.filter((p) => p.name.toLowerCase().includes(needle) || p.root_path.toLowerCase().includes(needle));
  });

  function onOpen(): void {
    query = '';
    cursor = Math.max(
      projects.findIndex((p) => p.id === ctrl.project?.id),
      0,
    );
  }

  function pick(projectId: string, close: () => void): void {
    store.drafts.setProject(store, projectId);
    query = '';
    cursor = 0;
    close();
    store.drafts.focusSeq += 1;
  }

  function onKey(event: KeyboardEvent, close: () => void): void {
    if (projects.length === 0) return;
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      cursor = (cursor + (event.key === 'ArrowDown' ? 1 : -1) + projects.length) % projects.length;
    } else if (event.key === 'Enter') {
      event.preventDefault();
      const picked = projects[cursor] ?? projects[0];
      if (picked !== undefined) pick(picked.id, close);
    }
  }
</script>

<span class="eliv-dr-pick">
  <Popover label={ctrl.project?.name ?? 'Choose project'} icon="folder" variant="ghost" size="sm" onopen={onOpen}>
    {#snippet children(close)}
      <div class="eliv-dr-pop">
        <div class="eliv-dr-pop-search">
          <Icon name="search" />
          <input
            class="eliv-dr-pop-input"
            type="search"
            bind:value={query}
            placeholder="Search projects…"
            aria-label="Search projects"
            oninput={() => (cursor = 0)}
            onkeydown={(event) => onKey(event, close)}
          />
        </div>

        <div class="eliv-dr-pop-list" role="listbox" aria-label="Projects">
          {#each projects as project, index (project.id)}
            {@const chosen = project.id === ctrl.project?.id}
            <button
              type="button"
              role="option"
              aria-selected={chosen}
              class="eliv-dr-pop-row"
              data-active={index === cursor ? '' : undefined}
              onclick={() => pick(project.id, close)}
              onpointerenter={() => (cursor = index)}
            >
              <span class="eliv-dr-mono" data-tone={projectTone(project.id)}>{projectMonogram(project.name)}</span>
              <span class="eliv-dr-pop-main">
                <span class="eliv-dr-pop-name">{project.name}</span>
                <PathText path={project.root_path} class="eliv-dr-pop-path" />
              </span>
              {#if chosen}
                <span class="eliv-dr-pop-check"><Icon name="check" /></span>
              {/if}
            </button>
          {:else}
            <div class="eliv-dr-pop-none">No matching projects</div>
          {/each}
        </div>

        <button
          type="button"
          class="eliv-dr-pop-row eliv-dr-pop-add"
          onclick={() => {
            close();
            store.openAddProject();
          }}
        >
          <span class="eliv-dr-pop-icon"><Icon name="plus" /></span>
          <span class="eliv-dr-pop-name">Add project…</span>
        </button>
      </div>
    {/snippet}
  </Popover>
</span>
