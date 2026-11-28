<script lang="ts">
  import { Button, Empty, Icon, Row, Rows, Search, Status, useToaster } from 'veil-ui';
  import { PathText, projectSessionCounts, sessionCountLabel, useWorkbench, type ProjectRecord } from '$core';

  const store = useWorkbench();
  const toaster = useToaster();
  const counts = $derived(projectSessionCounts(store.rootSessions));
  let removed = $state.raw<readonly ProjectRecord[]>([]);
  let showRemoved = $state(false);
  let query = $state('');
  /** Past this many projects the list gets a search. */
  const SEARCH_FROM = 8;
  const shown = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (q === '') return store.projects;
    return store.projects.filter((p) => p.name.toLowerCase().includes(q) || p.root_path.toLowerCase().includes(q));
  });

  $effect(() => {
    store.api
      .listProjects(true)
      .then((all) => {
        removed = all.filter((p) => p.archived);
      })
      .catch(() => null);
  });

  async function restore(project: ProjectRecord): Promise<void> {
    try {
      await store.addProject({ path: project.root_path, name: project.name });
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Restore failed');
    }
  }
</script>

<section class="eliv-set-card">
  <header class="eliv-set-card-head">
    <div class="eliv-set-card-copy">
      <h2 class="eliv-set-card-title">Projects</h2>
    </div>
    <Button variant="secondary" size="sm" icon="plus" onclick={() => store.openAddProject()}>Add project</Button>
  </header>
  {#if store.projects.length === 0}
    <div class="eliv-set-card-pad">
      <Empty icon="folder" title="No projects" compact>Add a folder to start sessions in it.</Empty>
    </div>
  {:else}
    {#if store.projects.length > SEARCH_FROM}
      <div class="eliv-proj-search">
        <Search bind:value={query} label="Filter projects" placeholder="Filter by name or folder…" />
      </div>
    {/if}
    {#if shown.length === 0}
      <div class="eliv-set-card-pad">
        <Empty icon="search" title="No matching projects" compact>Try another name or folder.</Empty>
      </div>
    {:else}
      <ul class="eliv-proj-list">
        {#each shown as project (project.id)}
          {@const stale = (store.projectHooks[project.id] ?? []).some((p) => p.stale)}
          <li class="eliv-proj-list-row">
            <button
              class="eliv-proj-item"
              type="button"
              aria-label={`${project.name} settings`}
              onclick={() => store.openSettings('projects', project.id)}
            >
              <span class="eliv-proj-item-main">
                <span class="eliv-proj-item-top">
                  <span class="eliv-proj-item-name">{project.name}</span>
                  {#if stale}
                    <Status tone="warn">Sync needed</Status>
                  {/if}
                </span>
                <PathText path={project.root_path} class="eliv-proj-row-path" />
              </span>
              <span class="eliv-proj-item-end">
                <span class="eliv-proj-count">{sessionCountLabel(counts.get(project.id))}</span>
                <span class="eliv-proj-item-chev" aria-hidden="true"><Icon name="chevron-right" /></span>
              </span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</section>

{#if removed.length > 0}
  <section class="eliv-set-card">
    <header class="eliv-set-card-head">
      <div class="eliv-set-card-copy">
        <h2 class="eliv-set-card-title">Removed</h2>
        <p class="eliv-set-card-desc">Their sessions and transcripts are kept.</p>
      </div>
      <Button variant="ghost" size="sm" onclick={() => (showRemoved = !showRemoved)}>
        {showRemoved ? 'Hide' : `Show ${String(removed.length)}`}
      </Button>
    </header>
    {#if showRemoved}
      <div class="eliv-set-card-body">
        <Rows>
          {#each removed as project (project.id)}
            <Row title={project.name}>
              {#snippet description()}
                <PathText path={project.root_path} class="eliv-proj-row-path" />
              {/snippet}
              {#snippet control()}
                <Button variant="secondary" size="sm" onclick={() => void restore(project)}>
                  Restore
                </Button>
              {/snippet}
            </Row>
          {/each}
        </Rows>
      </div>
    {/if}
  </section>
{/if}
